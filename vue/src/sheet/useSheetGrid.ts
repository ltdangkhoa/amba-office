/**
 * State of a canvas grid: the sheet layout (whole-sheet geometry), the tile
 * client feeding the cells around the viewport, the scroll and size of the visible box, and
 * the paint loop. Painting happens in one `requestAnimationFrame` after a scroll, a resize or
 * new data, never more than once per frame. The host's side (file reads, fonts, measuring) is
 * the port in `sheetPorts.ts`.
 */
import { onBeforeUnmount, onMounted, ref, shallowRef, watch, type Ref } from "vue";
import { warmOrder, type TileClient, type Viewport, type OfficeLocale } from "amba-office-render";
import { autofitTextWidth, decodeCharts, fitFrozen, LIGHT_PALETTE, loadChartImages, paintFrame, resolveChartFont, SheetGeometry, tileCellSource, type CellRect, type CellSource, type FindMarks, type GridChart, type GridContext as Ctx2D, type Palette, type TileStyle, type ViewState } from "amba-office-render";
import { createCellOverlay, type PendingCell as PendingInput } from "amba-office-render";
import { MeasureCache, fontFor } from "amba-office-render";
import { withSizes } from "amba-office-render";
import { releaseDisplayListImages, releaseCanvas } from "amba-office-render";
import type { SheetComplete, SheetGridPort, SheetLayoutData } from "./sheetPorts";
import { useSheetWheel } from "./useSheetWheel";
import { delayedFlag } from "./delayedFlag";
import { rasterTime, reportFrame } from "./gridFrameReport";
import { createSheetTiles, type SheetTiles } from "./sheetTiles";

export interface SheetGridOptions {
  /** The host's side: file reads, fonts, measuring. */
  host: SheetGridPort;
  sheetName: () => string | undefined;
  locale: () => OfficeLocale;
  showFormulas: () => boolean;
  /** The host's file version (mtime and size): a change makes the grid check the file. */
  fileVersion: () => string | number | undefined;
  selection: () => CellRect | null;
  /** The selected picture, shape or chart; a change repaints. */
  drawing?: () => GridChart | null;
  /** Mark the cells whose value the crate computed because the file stored none; absent: off. */
  computedMarks?: () => boolean;
  /** Mark the numbers that are stored as text; absent: off. */
  numberTextMarks?: () => boolean;
  /** The cell being typed in: its text is not painted under the editor. A change repaints. */
  editing?: () => { row: number; col: number } | null;
  /** The file is only shown: fewer cells are kept (`VIEW_CELL_BYTES`). */
  viewing?: boolean;
  /** Cells in use beside those on screen: they stay loaded. */
  inUse?: () => CellRect[];
  /** Find matches to mark; a change repaints. */
  find?: () => FindMarks | null;
  scroller: Ref<HTMLElement | null>;
  canvas: Ref<HTMLCanvasElement | null>;
  palette?: () => Palette;
  /** For tests: a canvas context (jsdom has none). */
  context?: (canvas: HTMLCanvasElement) => Ctx2D | null;
  /** Called after each painted frame (the overlay follows the scroll). */
  onFrame?: () => void;
  /**
   * The zoom the user chose for this file (1 = 100 %), or null to use the zoom the sheet
   * was saved with, as Excel opens it.
   */
  zoomChoice?: () => number | null;
  /**
   * A freeze the user chose for this view only (the file could not be written):
   * `{ rows, cols }`, or null for none; undefined shows the freeze the file has.
   */
  frozenView?: () => { rows: number; cols: number } | null | undefined;
  /** Another version of the sheet is shown: its cells before (null: not at hand) and now, without values being written. */
  onRead?: (old: CellSource | null, next: CellSource | null, version: string | undefined) => void;
}

/** Excel's zoom range. */
export const MIN_ZOOM = 0.1;
export const MAX_ZOOM = 4;
export const clampZoom = (z: number) => (Number.isFinite(z) && z > 0 ? Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, z)) : 1);

const FRAME_SAMPLES = 240;
/** Sheets up to this many cells (used range) are loaded whole in the background. */
export const WARM_MAX_CELLS = 1_500_000;
/** Cells kept, by their estimated size with texts and styles: about 32 MB. */
export const CELL_BYTES = 32 * 1024 * 1024;
/** The same for a file that is only shown: about 16 MB. */
export const VIEW_CELL_BYTES = 16 * 1024 * 1024;
/** The warm-up starts this long after a sheet is shown, so it never competes with the open. */
const WARM_DELAY_MS = 400;

export function useSheetGrid(o: SheetGridOptions) {
  const host = o.host;
  const layout = shallowRef<SheetLayoutData | null>(null);
  const geometry = shallowRef<SheetGeometry | null>(null);
  const error = ref<string | null>(null);
  const loading = ref(false);
  /**
   * `opening` shows (after 300 ms) while another sheet or file is opened, until
   * its first viewport tiles answer; `readingWhole` while a large sheet's whole read runs after
   * its head is shown (a host's edits and Find wait for it).
   */
  const opening = delayedFlag();
  const readingWhole = delayedFlag();
  /** The shown client's first viewport answer ends `opening`. */
  let openingWaits = false;
  function opened() {
    if (!openingWaits) return;
    openingWaits = false;
    opening.end();
  }
  /**
   * View pixels are sheet pixels at 100 %: `view` is the scroller's box and scroll divided by
   * `zoom`, the canvas paints scaled by it and the HTML overlay is scaled by CSS, so geometry,
   * hit-testing and sizes never see the zoom.
   */
  const view = ref<ViewState>({ width: 0, height: 0, scrollLeft: 0, scrollTop: 0 });
  /** The shown zoom: the user's choice, else the sheet's saved `zoomScale`, else 100 %. */
  const zoom = ref(1);
  /** The layout's geometry before `fitFrozen` (frozen panes as in the file). */
  let fileGeometry: SheetGeometry | null = null;
  /** The file's freeze is wider or taller than the view, so it scrolls. */
  const frozenLoose = ref(false);
  /** Bumped when tiles arrive, so cell-dependent views (formula bar) refresh. */
  const dataVersion = ref(0);
  /** Charts anchored on the shown sheet, painted over the cells. */
  const charts = shallowRef<GridChart[]>([]);
  // Replaced charts (another sheet, file version) close their decoded pictures at once.
  watch(charts, (_now, before) => releaseDisplayListImages(before.map((c) => c.list)));
  let chartSeq = 0;
  const frameMs: number[] = [];

  let tiles: SheetTiles | null = null;
  let source: CellSource | null = null;
  /** The last cells known to be of one version: what a new version is compared with (`onRead`). */
  let ground: SheetTiles | null = null;
  let measure: MeasureCache | null = null;
  let ctx: Ctx2D | null = null;
  let raf = 0;
  let lastViewportKey = "";
  let loadSeq = 0;
  /** Committed values shown until the reloaded tiles hold them. */
  const overlay = createCellOverlay(() => o.locale());
  /** The last layout read from the host, and the sizes painted over it (`previewSizes`). */
  let hostLayout: SheetLayoutData | null = null;
  type SizeEntry = { cols: Map<number, number>; rows: Map<number, number>; settled: boolean };
  let sizeEntries: SizeEntry[] = [];

  /** The geometry of a layout, with the view-only freeze over the file's (see `frozenView`). */
  function geoOf(l: SheetLayoutData): SheetGeometry {
    const f = o.frozenView?.();
    return SheetGeometry.fromLayout(f === undefined ? l : { ...l, frozen: f ? { rows: f.rows, cols: f.cols, topLeft: null } : null });
  }

  function setGeometry(geo: SheetGeometry | null) {
    fileGeometry = geo;
    fitGeometry();
  }

  /** Applies `fitFrozen` for the current view size. */
  function fitGeometry() {
    const geo = fileGeometry ? fitFrozen(fileGeometry, view.value) : null;
    if (geo !== geometry.value) geometry.value = geo;
    frozenLoose.value = !!geo && (geo.looseCols > 0 || geo.looseRows > 0);
  }

  function zoomFor(l: SheetLayoutData | null): number {
    const chosen = o.zoomChoice?.();
    if (chosen) return clampZoom(chosen);
    return l?.zoom ? clampZoom(l.zoom / 100) : 1;
  }

  /** Applies the zoom, keeping the top-left cell of the view in place. */
  function applyZoom(z: number) {
    const s = o.scroller.value;
    if (z === zoom.value) return;
    const v = view.value;
    zoom.value = z;
    if (s) {
      s.scrollLeft = v.scrollLeft * z;
      s.scrollTop = v.scrollTop * z;
    }
    readView();
    schedule();
  }

  function context(): Ctx2D | null {
    const c = o.canvas.value;
    if (!c) return null;
    if (!ctx) ctx = o.context ? o.context(c) : (c.getContext("2d", { alpha: false }) as Ctx2D | null);
    if (ctx && !measure) {
      // Measuring on its own context keeps the paint context's font untouched.
      const m = !o.context && typeof document !== "undefined" ? document.createElement("canvas").getContext("2d") : null;
      measure = new MeasureCache(m ?? ctx, 50_000, true);
    }
    return ctx;
  }

  /** The number of the layout read that runs. */
  let reading = 0;
  const versions = createSheetTiles({
    shown: () => tiles,
    reads: () => loadSeq,
    busy: () => reading !== 0 || pendingVersion !== null,
    reread: () => load(),
  });

  function newTiles(l: SheetLayoutData) {
    const file = host.source();
    if (!file) return null;
    const t = versions.open(file, o.sheetName() ?? null, o.locale(), l.fileVersion, {
      // A replacement client fills in silently; only the shown one repaints.
      onTile: () => {
        if (t !== tiles) return;
        opened();
        dataVersion.value++;
        schedule();
      },
      onDecoded: (tile) => host.live?.tile(tile),
      budgetBytes: o.viewing ? VIEW_CELL_BYTES : CELL_BYTES,
      inUse: o.inUse,
      trace: host.perf ? { tile: (p) => host.perf?.sink()?.tile?.(p), request: (r) => host.perf?.sink()?.request?.(r) } : undefined,
    });
    return t;
  }

  /** Loads what is on screen into cells not shown yet. */
  async function fill(t: SheetTiles, geo: SheetGeometry) {
    readView();
    const want = viewportOf(geo, view.value, t.client);
    if (await t.client.setViewport(want.rects)) versions.filled(t);
    return want.key;
  }

  /** The file, sheet and language a layout belongs to; another one starts from scratch. */
  const keyOf = () => JSON.stringify([host.fileKey(), o.sheetName() ?? null, o.locale()]);
  let shownKey = "";
  /** Bumped when a replacement starts or is dropped; a stale one never swaps in. */
  let swapSeq = 0;
  let pendingVersion: string | null = null;

  function show(l: SheetLayoutData, geo: SheetGeometry, next: SheetTiles | null, key: string, viewportKey: string, seq: number) {
    const last = tiles;
    tiles = next;
    overlay.shown(seq, l.fileVersion);
    source = next && overlay.wrap(tileCellSource((r, c) => next.client.tileAt(r, c), next.client.tileCols));
    if (key !== shownKey) {
      sizeEntries = [];
      applyZoom(zoomFor(l));
    }
    hostLayout = l;
    host.live?.layout(l);
    host.perf?.layout({ t: performance.now(), sheetIndex: l.sheetIndex, fileVersion: l.fileVersion, complete: l.complete !== false, rowsRead: l.rowsRead ?? null, lastRow: l.lastRow });
    // Written sizes are in this layout; those still being written are painted over it.
    sizeEntries = sizeEntries.filter((e) => !e.settled);
    if (sizeEntries.length) showSizes();
    else {
      layout.value = l;
      setGeometry(geo);
    }
    lastViewportKey = viewportKey;
    shownKey = key;
    pendingVersion = null;
    dataVersion.value++;
    if (next?.differs) {
      if (last !== ground) versions.drop(last);
      ground?.client.stopWarm();
    } else {
      o.onRead?.(ground?.sound ?? null, next?.sound ?? null, l.fileVersion);
      versions.drop(last);
      if (ground !== last) versions.drop(ground);
      ground = next;
    }
    versions.follow();
    void loadCharts(key, l.fileVersion ?? null);
    scheduleWarm();
  }

  let warmTimer: ReturnType<typeof setTimeout> | null = null;
  /**
   * Loads the whole shown sheet in the background when it is small enough:
   * nearest the view first, at idle priority in the tile client; another sheet or file replaces
   * the client, which cancels it.
   */
  function scheduleWarm() {
    if (warmTimer) clearTimeout(warmTimer);
    warmTimer = null;
    const t = tiles;
    const l = layout.value;
    if (!t || !l || l.lastRow === null || l.lastCol === null) return;
    if ((l.lastRow + 1) * (l.lastCol + 1) > WARM_MAX_CELLS) return;
    warmTimer = setTimeout(() => {
      warmTimer = null;
      if (t !== tiles) return;
      const c = t.client;
      const v = view.value;
      const geo = geometry.value;
      const from = geo ? { tr: Math.floor(geo.rows.indexAt(v.scrollTop) / c.tileRows), tc: Math.floor(geo.cols.indexAt(v.scrollLeft) / c.tileCols) } : { tr: 0, tc: 0 };
      c.warm(warmOrder(Math.floor(l.lastRow! / c.tileRows), Math.floor(l.lastCol! / c.tileCols), from));
    }, WARM_DELAY_MS);
  }

  /**
   * Head-first sheets: a large sheet's layout may cover its head only
   * (`complete: false`). `awaiting` is that partial layout, shown (a first open) or held back
   * (a reload of the shown sheet keeps the old tiles until the whole sheet is read);
   * `lastComplete` is the latest completion for this file, which can arrive before the layout.
   * A completion for another file, sheet, version or a closed grid is never applied. One for a
   * sheet that is shown whole brings marks: its cells are loaded again.
   */
  let awaiting: { key: string; partial: SheetLayoutData; shown: boolean } | null = null;
  function setAwaiting(a: typeof awaiting) {
    awaiting = a;
    if (!a) readingWhole.end();
    else if (!readingWhole.running()) readingWhole.begin();
  }
  let lastComplete: SheetComplete | null = null;
  let closed = false;

  function onComplete(e: SheetComplete) {
    if (closed) return;
    lastComplete = e;
    void applyComplete();
  }

  /** Waits for the whole sheet of `l` when it is partial; true when it is. */
  function awaitWhole(l: SheetLayoutData, key: string, shown: boolean): boolean {
    setAwaiting(l.complete === false && l.fileVersion ? { key, partial: l, shown } : null);
    if (awaiting) void applyComplete();
    return !!awaiting;
  }

  async function applyComplete() {
    const w = awaiting;
    const e = lastComplete;
    const l = hostLayout;
    if (!w && e?.layout && !reading && l && l.complete !== false && shownKey === keyOf()) {
      if (e.sheetIndex !== l.sheetIndex || e.fileVersion !== (pendingVersion ?? l.fileVersion)) return;
      lastComplete = null;
      return void (await swapIn(e.layout, shownKey));
    }
    if (!w || !e || e.sheetIndex !== w.partial.sheetIndex || e.fileVersion !== w.partial.fileVersion || w.key !== keyOf()) return;
    setAwaiting(null);
    lastComplete = null;
    if (e.layout) await swapIn(e.layout, w.key);
    else {
      console.warn("The whole sheet could not be read:", e.error);
      // A reload held back for it shows the head; a shown head stays.
      if (!w.shown) await swapIn(w.partial, w.key);
    }
  }

  /** Swaps `l` in for the shown sheet once its viewport tiles are loaded (no blank frame). */
  async function swapIn(l: SheetLayoutData, key: string) {
    const mine = ++swapSeq;
    // A layout read that begins meanwhile is not this one: a value written meanwhile stays shown.
    const seq = loadSeq;
    pendingVersion = l.fileVersion ?? null;
    const geo = geoOf(l);
    const next = newTiles(l);
    const viewportKey = next ? await fill(next, geo) : "";
    if (mine !== swapSeq || closed || key !== keyOf()) return versions.drop(next);
    show(l, geo, next, key, viewportKey, seq);
    opened();
    schedule();
  }

  /**
   * The charts of the shown sheet, drawn by the crate. The old
   * charts stay painted until the answer arrives; a failure leaves the sheet without charts.
   */
  /** Bumped when the charts' pictures have decoded: the next scheduled paint draws them. */
  let imagesGen = 0;
  async function loadCharts(key: string, version: string | null) {
    const seq = ++chartSeq;
    const file = host.source();
    if (!file) return;
    try {
      const r = await file.drawings(o.sheetName() ?? null, o.locale());
      if (seq !== chartSeq || key !== shownKey || version !== (layout.value?.fileVersion ?? null)) return;
      const drawn = decodeCharts(r.drawings, (c, e) => console.warn(`Chart ${c.name} could not be decoded:`, e));
      // Before the charts show: the first paint already asks for the faces it needs.
      for (const c of drawn) for (const f of c.list.fonts) host.fonts.request(resolveChartFont(f, 12));
      charts.value = drawn;
      loadChartImages(drawn, () => {
        if (charts.value !== drawn) return;
        imagesGen++;
        schedule();
      });
    } catch (e) {
      if (seq !== chartSeq) return;
      console.warn("Failed to load the sheet's charts:", e);
      charts.value = [];
    }
    schedule();
  }

  /**
   * Loads the sheet layout. Another file, sheet or language starts from scratch. The same
   * sheet again (an edit, the file changed on disk) is double-buffered: the old tiles stay
   * painted until the new layout's tiles for the viewport have arrived, then both swap in
   * one frame, so the grid never paints blank. An unchanged file (the layout's `fileVersion`
   * from the host) costs the layout call only: no tiles, no repaint.
   */
  async function load(): Promise<void> {
    const seq = ++loadSeq;
    const file = host.source();
    const key = keyOf();
    const fresh = key !== shownKey || !layout.value;
    if (fresh || !file) {
      swapSeq++;
      pendingVersion = null;
      versions.drop(tiles);
      versions.drop(ground);
      versions.reset();
      tiles = ground = null;
      source = null;
      lastViewportKey = "";
      shownKey = "";
      overlay.clear();
      chartSeq++;
      charts.value = [];
      setAwaiting(null);
      openingWaits = false;
    }
    if (!file) return void opening.end();
    reading = seq;
    const openToken = fresh ? opening.begin() : 0;
    if (fresh) {
      loading.value = true;
      error.value = null;
    }
    try {
      // A first paint waits (briefly) for the host's first faces, so it is not drawn
      // with a fallback font and redrawn a moment later.
      const [l] = await Promise.all([file.layout(o.sheetName() ?? null), fresh ? host.fonts.preload() : null]);
      if (seq !== loadSeq) return;
      if (!fresh && l.fileVersion) {
        const same = l.fileVersion === layout.value?.fileVersion;
        // The file changed under the shown cells while this layout was read: it may be from before that.
        if (same && tiles?.differs && tiles.since === seq) return await load();
        if (same && !tiles?.differs) {
          // Unchanged: a replacement still loading for an older answer is dropped.
          if (pendingVersion !== null && pendingVersion !== l.fileVersion) {
            swapSeq++;
            pendingVersion = null;
          }
          if (overlay.shown(seq, l.fileVersion)) {
            dataVersion.value++;
            schedule();
          }
          return;
        }
        if (l.fileVersion === pendingVersion) return; // already on its way
        if (l.complete === false) {
          // Only the head of the new version: the shown sheet stays until the whole one is read.
          swapSeq++;
          pendingVersion = l.fileVersion;
          awaitWhole(l, key, false);
          return;
        }
      }
      const mine = ++swapSeq;
      pendingVersion = l.fileVersion ?? null;
      const geo = geoOf(l);
      const next = newTiles(l);
      const viewportKey = !fresh && next ? await fill(next, geo) : "";
      if (mine !== swapSeq) return versions.drop(next);
      show(l, geo, next, key, viewportKey, seq);
      if (!fresh) opened();
      else {
        openingWaits = !!next;
        if (!next) opening.end(openToken);
      }
      awaitWhole(l, key, true);
    } catch (e) {
      if (seq !== loadSeq) return;
      if (!fresh) {
        // The shown sheet stays; the next change or reload tries again.
        console.error("Failed to reload the sheet layout:", e);
        opened();
        if (tiles?.differs) versions.later();
        return;
      }
      error.value = e instanceof Error ? e.message : String(e);
      opening.end(openToken);
      layout.value = null;
      hostLayout = null;
      setGeometry(null);
    } finally {
      if (seq === loadSeq) loading.value = false;
      if (reading === seq) {
        reading = 0;
        void applyComplete();
      }
    }
    schedule();
  }

  function readView() {
    const s = o.scroller.value;
    if (!s) return;
    const v = view.value;
    const z = zoom.value;
    const next = { width: s.clientWidth / z, height: s.clientHeight / z, scrollLeft: s.scrollLeft / z, scrollTop: s.scrollTop / z };
    if (v.width !== next.width || v.height !== next.height || v.scrollLeft !== next.scrollLeft || v.scrollTop !== next.scrollTop) {
      const resized = v.width !== next.width || v.height !== next.height;
      view.value = next;
      if (resized) fitGeometry();
    }
  }

  /** Tiles for the four panes and for merges whose top-left cell is outside them. */
  function viewportOf(geo: SheetGeometry, v: ViewState, c: TileClient) {
    const rects: Viewport[] = [];
    for (const reg of geo.regions(v)) {
      rects.push({ firstRow: reg.r0, lastRow: reg.r1, firstCol: reg.c0, lastCol: reg.c1 });
      for (const m of geo.mergesIn(reg.r0, reg.r1, reg.c0, reg.c1)) {
        if (m.firstRow < reg.r0 || m.firstCol < reg.c0) rects.push({ firstRow: m.firstRow, lastRow: m.firstRow, firstCol: m.firstCol, lastCol: m.firstCol });
      }
    }
    const key = rects.map((r) => `${Math.floor(r.firstRow / c.tileRows)}-${Math.floor(r.lastRow / c.tileRows)}:${Math.floor(r.firstCol / c.tileCols)}-${Math.floor(r.lastCol / c.tileCols)}`).join("|");
    return { rects, key };
  }

  function requestTiles(geo: SheetGeometry, v: ViewState) {
    const t = tiles;
    if (!t) return;
    const { rects, key } = viewportOf(geo, v, t.client);
    if (key === lastViewportKey) return;
    lastViewportKey = key;
    void t.client.setViewport(rects).then((got) => {
      if (t !== tiles) return;
      // Answered or given up (a failed tile): either way the open is over.
      opened();
      if (got) {
        versions.filled(t);
        dataVersion.value++;
        schedule();
      }
    });
  }

  /**
   * What the last painted frame showed. A scheduled paint that would draw the same frame again
   * is skipped: a request re-armed every frame (a resize or font notice, a scroll
   * event that did not move) then costs a comparison, not a full paint of a wide sheet.
   */
  let painted: unknown[] | null = null;
  /** Bumped when measured widths are dropped: the same frame lays text out anew. */
  let measureGen = 0;

  function paint(force = true) {
    raf = 0;
    const perf = host.perf?.sink() ?? null;
    const tStart = perf ? performance.now() : 0;
    // The wheel's deltas move the scroller in this frame, with the cells.
    wheel.apply();
    readView();
    const geo = geometry.value;
    const canvas = o.canvas.value;
    const c = context();
    const v = view.value;
    if (!geo || !canvas || !c || !source || !measure || v.width <= 0 || v.height <= 0) return;
    const z = zoom.value;
    // Device pixels per view pixel: the screen's ratio times the zoom.
    const dpr = (typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1) * z;
    const w = Math.round(v.width * dpr);
    const h = Math.round(v.height * dpr);
    const resized = canvas.width !== w || canvas.height !== h;
    if (resized) {
      canvas.width = w;
      canvas.height = h;
      canvas.style.width = `${v.width * z}px`;
      canvas.style.height = `${v.height * z}px`;
    }
    const palette = o.palette?.() ?? LIGHT_PALETTE;
    const showFormulas = o.showFormulas();
    const selection = o.selection();
    const find = o.find?.() ?? null;
    const drawing = o.drawing?.() ?? null;
    const computedMarks = o.computedMarks?.() ?? false;
    const numberTextMarks = o.numberTextMarks?.() ?? false;
    const editing = o.editing?.() ?? null;
    const frame = [geo, source, v.width, v.height, v.scrollLeft, v.scrollTop, dpr, dataVersion.value, charts.value, JSON.stringify(palette), showFormulas, JSON.stringify(selection), find, measureGen, drawing, imagesGen, computedMarks, numberTextMarks, editing?.row, editing?.col];
    if (!force && !resized && painted?.every((x, i) => x === frame[i])) return;
    painted = frame;
    measure.setDpr(dpr);
    const t0 = performance.now();
    paintFrame(c, { geo, view: v, dpr, source, measure, palette, showFormulas, computedMarks, numberTextMarks, editing, selection, find, charts: charts.value, drawing });
    const paintMs = performance.now() - t0;
    // Development probe: a 1-pixel read waits for the canvas to be rasterized, so the
    // recorder sees the drawing cost WebKit otherwise pays outside this script.
    const rasterMs = perf?.rasterProbe ? rasterTime(c) : undefined;
    frameMs.push(paintMs);
    if (frameMs.length > FRAME_SAMPLES) frameMs.shift();
    requestTiles(geo, v);
    o.onFrame?.();
    if (perf?.frame) {
      const c = tiles?.client;
      reportFrame(perf, { t0: tStart, paintMs, left: v.scrollLeft, top: v.scrollTop, measureMisses: measure?.misses ?? 0, canvasResized: resized, rasterMs }, c, c ? viewportOf(geo, v, c).rects : []);
    }
  }

  /** Development only (with `host.perf`): drops the decoded tiles and measured widths, as on a first open. */
  function resetCold() {
    if (!host.perf) return;
    tiles?.client.clear();
    lastViewportKey = "";
    measure?.clear();
    measureGen++;
    schedule();
    scheduleWarm();
  }

  const paintScheduled = () => paint(false);
  function schedule() {
    if (raf) return;
    raf = typeof requestAnimationFrame !== "undefined" ? requestAnimationFrame(paintScheduled) : (setTimeout(paintScheduled, 0) as unknown as number);
  }

  /** Paints now (tests). */
  function flush() {
    if (raf) {
      if (typeof cancelAnimationFrame !== "undefined") cancelAnimationFrame(raf);
      raf = 0;
    }
    paint();
  }

  function scrollTo(left: number, top: number) {
    const s = o.scroller.value;
    if (!s) return;
    // An explicit position wins over wheel deltas not painted yet.
    wheel.clear();
    s.scrollLeft = left * zoom.value;
    s.scrollTop = top * zoom.value;
    readView();
    schedule();
  }

  /**
   * Paints `inputs` (being written) at once; `settle` before the reload that reads them back,
   * `drop` when the write is refused.
   */
  function preview(inputs: PendingInput[]) {
    return overlay.add(inputs, cellAt, () => loadSeq, () => {
      dataVersion.value++;
      schedule();
    });
  }

  /**
   * Paints new column widths (stored characters) and row heights (points) at once.
   * They stay painted over every reload until `settle` (the write landed: the next layout
   * read holds them) and that reload, so a resize waiting behind another write
   * never flickers back; `drop` takes them away when the write is refused.
   */
  function previewSizes(cols: Map<number, number>, rows: Map<number, number>) {
    if (!hostLayout) return { settle() {}, drop() {} };
    const entry: SizeEntry = { cols, rows, settled: false };
    sizeEntries.push(entry);
    showSizes();
    return {
      settle() {
        entry.settled = true;
      },
      drop() {
        const i = sizeEntries.indexOf(entry);
        if (i < 0) return;
        sizeEntries.splice(i, 1);
        showSizes();
      },
    };
  }

  /** The host's layout with the sizes still being written painted over it. */
  function showSizes() {
    if (!hostLayout) return;
    let l = hostLayout;
    for (const e of sizeEntries) l = withSizes(l, e.cols, e.rows);
    layout.value = l;
    setGeometry(geoOf(l));
    dataVersion.value++;
    schedule();
  }

  /** Width of `text` in a cell of `style` for AutoFit (`autofitTextWidth`). */
  function textWidth(style: TileStyle, text: string): number {
    context();
    return measure ? autofitTextWidth(measure, fontFor(style), text) : 0;
  }

  function cellAt(row: number, col: number) {
    return source?.cellAt(row, col) ?? null;
  }

  /** The cell, loading its tile when it is not cached (copy, data edges). */
  async function cellLoaded(row: number, col: number) {
    if (!tiles || !source) return null;
    if (!source.loaded(row, col)) await tiles.client.load(row, col);
    return cellAt(row, col);
  }

  function isLoaded(row: number, col: number) {
    return !!source?.loaded(row, col);
  }

  /** Whether a text begun on this cell can be placed: the cell is of the version the next one is compared with (`onRead`). */
  const grounded = (row: number, col: number) => !tiles?.differs || (tiles === ground && tiles.sound.loaded(row, col));

  function frameStats() {
    const sorted = [...frameMs].sort((a, b) => a - b);
    const q = (p: number) => (sorted.length ? sorted[Math.min(sorted.length - 1, Math.floor(p * sorted.length))] : 0);
    return { frames: sorted.length, median: q(0.5), p95: q(0.95), max: sorted[sorted.length - 1] ?? 0, measure: measure ? { size: measure.size, hits: measure.hits, misses: measure.misses } : null, tiles: tiles?.client.stats() ?? null };
  }

  const onScrolled = host.perf ? () => host.perf?.sink()?.scroll?.(performance.now()) : undefined;
  const wheel = useSheetWheel({ scroller: o.scroller, zoom: () => zoom.value, schedule, onScroll: onScrolled });

  let resize: ResizeObserver | null = null;
  const onScroll = () => {
    onScrolled?.();
    schedule();
  };
  // A face that arrives after a paint changes text widths: measure again, repaint once.
  const stopFonts = host.fonts.onLoaded(() => {
    measure?.clear();
    measureGen++;
    schedule();
  });
  onMounted(() => {
    watch(
      o.scroller,
      (el, old) => {
        old?.removeEventListener("scroll", onScroll);
        el?.addEventListener("scroll", onScroll, { passive: true });
        if (typeof ResizeObserver !== "undefined") {
          resize?.disconnect();
          resize = new ResizeObserver(() => schedule());
          if (el) resize.observe(el);
        }
        schedule();
      },
      { immediate: true },
    );
  });
  let stopComplete: (() => void) | null = null;
  void host.onSheetComplete(onComplete).then((stop) => (closed ? stop() : (stopComplete = stop)));
  // Memory readout: bytes of the shown sheet's tile cache.
  const unregisterMem = host.memory?.(() => tiles?.client.stats().bytes ?? 0);
  onBeforeUnmount(() => {
    closed = true;
    // What is still being read is for nobody.
    loadSeq++;
    swapSeq++;
    stopComplete?.();
    setAwaiting(null);
    openingWaits = false;
    opening.end();
    lastComplete = null;
    unregisterMem?.();
    stopFonts();
    if (warmTimer) clearTimeout(warmTimer);
    o.scroller.value?.removeEventListener("scroll", onScroll);
    resize?.disconnect();
    if (raf && typeof cancelAnimationFrame !== "undefined") cancelAnimationFrame(raf);
    versions.drop(tiles);
    versions.drop(ground);
    versions.reset();
    // The grid closed: its chart pictures and canvas pixels go now, not at the next collection.
    releaseDisplayListImages(charts.value.map((c) => c.list));
    charts.value = [];
    releaseCanvas(o.canvas.value);
    // Whatever still holds this closed grid no longer holds the sheet.
    tiles = ground = null;
    source = null;
    hostLayout = null;
    fileGeometry = null;
    layout.value = null;
    geometry.value = null;
    chartSeq++;
    awaiting = null;
    painted = null;
    measure?.clear();
    measure = null;
    ctx = null;
  });

  // Compared as a string: a host refresh handing over equal values is no change.
  watch(() => JSON.stringify([keyOf(), o.fileVersion() ?? null]), () => void load(), { immediate: true });
  watch(() => [o.showFormulas(), o.selection()], () => schedule(), { deep: true });
  watch(() => o.find?.(), () => schedule());
  watch(
    () => {
      const f = o.frozenView?.();
      return f === undefined ? "file" : JSON.stringify(f);
    },
    () => {
      if (!layout.value) return;
      lastViewportKey = "";
      setGeometry(geoOf(layout.value));
      dataVersion.value++;
      schedule();
    },
  );
  watch(() => o.zoomChoice?.() ?? null, () => applyZoom(zoomFor(layout.value)));

  return { layout, geometry, view, zoom, frozenLoose, error, loading, opening: opening.shown, readingWhole: readingWhole.shown, dataVersion, charts, schedule, flush, scrollTo, cellAt, cellLoaded, isLoaded, grounded, frameStats, resetCold, reload: load, preview, previewSizes, textWidth };
}
