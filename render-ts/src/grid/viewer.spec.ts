import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fakeWorkbook, recordingContext, texts, type DrawCall, type FakeSheet } from "./canvasTestKit.testkit.js";
import { GridViewer, TILE_COLS, TILE_ROWS, type GridSelectionChangeDetail, type GridViewerOptions, type Span } from "./viewer.js";

// ─── Harness: jsdom has no layout, canvas, rAF queue or media queries ───

let frames: FrameRequestCallback[] = [];
let W = 640;
let H = 400;
let reduce = false;
let calls: DrawCall[] = [];
let dprListeners: (() => void)[] = [];

const descriptors = ["clientWidth", "clientHeight"].map((p) => [p, Object.getOwnPropertyDescriptor(HTMLElement.prototype, p)] as const);

beforeEach(() => {
  frames = [];
  W = 640;
  H = 400;
  reduce = false;
  calls = [];
  dprListeners = [];
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => frames.push(cb));
  vi.stubGlobal("cancelAnimationFrame", () => {});
  vi.stubGlobal("devicePixelRatio", 2);
  vi.stubGlobal("matchMedia", (q: string) => ({
    matches: q.includes("reduced-motion") ? reduce : false,
    addEventListener: (_: string, f: () => void) => dprListeners.push(f),
    removeEventListener: (_: string, f: () => void) => (dprListeners = dprListeners.filter((g) => g !== f)),
  }));
  const isViewer = (el: HTMLElement) => el.classList.contains("amba-grid-viewer");
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get() { return isViewer(this) ? W : 0; } });
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get() { return isViewer(this) ? H : 0; } });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(function () {
    const rec = recordingContext();
    calls = rec.calls;
    return rec.ctx as unknown as CanvasRenderingContext2D;
  } as never);
});

afterEach(() => {
  for (const [p, d] of descriptors) if (d) Object.defineProperty(HTMLElement.prototype, p, d);
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  document.body.replaceChildren();
});

async function settle(): Promise<void> {
  for (let k = 0; k < 100; k++) {
    await new Promise((r) => setTimeout(r, 0));
    const f = frames.splice(0);
    if (f.length === 0) return;
    for (const cb of f) cb(0);
  }
}

interface Fetch {
  rows: Span;
  cols: Span;
  signal: AbortSignal;
  resolve(): void;
}

const SHEET: FakeSheet = {
  name: "S",
  cells: [
    { row: 0, col: 0, value: "Tên" },
    { row: 0, col: 1, value: "Số" },
    { row: 1, col: 0, value: "táo" },
    { row: 1, col: 1, value: 12, text: "12" },
    { row: 2, col: 0, value: "lê\tđỏ" },
    { row: 2, col: 1, value: 7, text: "7" },
    { row: 300, col: 3, value: "xa" },
  ],
};

function mount(over: Partial<GridViewerOptions> = {}, sheet: FakeSheet = SHEET, manual = false) {
  const wb = fakeWorkbook([sheet]);
  const fetches: Fetch[] = [];
  const fetchTile = vi.fn((rows: Span, cols: Span, signal: AbortSignal) => {
    const bytes = wb.tile(sheet.name, rows[0], cols[0], rows[1] - rows[0], cols[1] - cols[0]);
    if (!manual) return Promise.resolve(bytes);
    return new Promise<ArrayBuffer | Uint8Array>((res) => fetches.push({ rows, cols, signal, resolve: () => res(bytes) }));
  });
  const container = document.createElement("div");
  document.body.appendChild(container);
  const viewer = new GridViewer(container, { layout: wb.layout(sheet.name), fetchTile, ...over });
  const scroll = (top: number, left = 0) => {
    viewer.element.scrollTop = top;
    viewer.element.scrollLeft = left;
    viewer.element.dispatchEvent(new Event("scroll"));
  };
  return { wb, viewer, container, fetchTile, fetches, scroll };
}

const mouse = (el: EventTarget, type: string, x: number, y: number, extra: MouseEventInit = {}) =>
  el.dispatchEvent(new MouseEvent(type, { clientX: x, clientY: y, button: 0, bubbles: true, cancelable: true, ...extra }));
const key = (el: Element, k: string, extra: KeyboardEventInit = {}) => el.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true, ...extra }));

/** View point of the middle of a cell (no scroll, headers on, 64 × 20 px cells). */
const at = (v: GridViewer, row: number, col: number): [number, number] => {
  const geo = (v as unknown as { geo: { headerW: number; headerH: number } }).geo;
  return [geo.headerW + col * 64 + 30, geo.headerH + row * 20 + 10];
};

describe("GridViewer (VIEWER-070-TS)", () => {
  it("builds a scroll element, a sticky canvas with a grid role and a spacer of the sheet's size", async () => {
    const { viewer, container } = mount({ label: "Sales" });
    await settle();
    expect(container.tabIndex).toBe(0);
    const c = viewer.canvas;
    expect(c.getAttribute("role")).toBe("grid");
    expect(c.getAttribute("aria-label")).toBe("Sales");
    expect(c.getAttribute("aria-rowcount")).toBe("301");
    expect(c.style.position).toBe("sticky");
    expect([c.width, c.height]).toEqual([W * 2, H * 2]);
    const spacer = viewer.element.firstElementChild as HTMLElement;
    // 301 used rows + 30 margin rows of 20 px plus the header; 26 columns minimum of 64 px.
    expect(spacer.style.height).toBe(`${20 + 331 * 20}px`);
    expect(parseFloat(spacer.style.width)).toBeGreaterThanOrEqual(26 * 64);
  });

  it("fetches the visible tile blocks with half-open spans and paints their cells and headers", async () => {
    const { fetchTile } = mount();
    await settle();
    expect(fetchTile).toHaveBeenCalledTimes(1);
    // Columns stop at the sheet's extent (26 columns at least, used range plus a margin).
    expect(fetchTile.mock.calls[0].slice(0, 2)).toEqual([[0, TILE_ROWS], [0, Math.min(TILE_COLS, 26)]]);
    const shown = texts(calls);
    expect(shown).toEqual(expect.arrayContaining(["Tên", "táo", "12", "A", "B", "1", "2"]));
  });

  it("headers: false paints no row numbers or column letters", async () => {
    mount({ headers: false });
    await settle();
    const shown = texts(calls);
    expect(shown).toContain("Tên");
    expect(shown).not.toContain("A");
  });

  it("keeps at most 3 fetches in flight, aborts blocks that left the view and fetches nearer ones", async () => {
    W = 3000;
    H = 3000;
    const { fetches, scroll } = mount({}, SHEET, true);
    await settle();
    expect(fetches.length).toBe(3);
    scroll(200 * 20);
    await settle();
    expect(fetches.slice(0, 3).every((f) => f.signal.aborted)).toBe(true);
    expect(fetches.filter((f) => !f.signal.aborted).length).toBeLessThanOrEqual(3);
    expect(fetches[3].rows[0]).toBeGreaterThan(0);
  });

  it("frozen rows and columns stay painted while the sheet scrolls", async () => {
    const sheet: FakeSheet = { ...SHEET, layout: { frozen: { rows: 1, cols: 1, topLeft: [1, 1] } } };
    const { scroll } = mount({}, sheet);
    await settle();
    calls.length = 0;
    scroll(290 * 20, 64);
    await settle();
    const shown = texts(calls);
    expect(shown).toContain("Tên");
    expect(shown).toContain("xa");
    expect(shown).not.toContain("táo");
  });

  it("a click selects a cell, shift-click and drag a range, with selectionchange in A1", async () => {
    const { viewer } = mount();
    await settle();
    const seen: string[] = [];
    viewer.addEventListener("selectionchange", (e) => seen.push((e as CustomEvent<GridSelectionChangeDetail>).detail.range));
    mouse(viewer.canvas, "mousedown", ...at(viewer, 1, 1));
    mouse(document, "mouseup", 0, 0);
    mouse(viewer.canvas, "mousedown", ...at(viewer, 2, 0), { shiftKey: true });
    mouse(document, "mouseup", 0, 0);
    mouse(viewer.canvas, "mousedown", ...at(viewer, 0, 0));
    mouse(document, "mousemove", ...at(viewer, 2, 1));
    mouse(document, "mouseup", 0, 0);
    expect(seen).toEqual(["B2", "A2:B3", "A1", "A1:B3"]);
    await settle();
    expect(calls.some((c) => c.op === "fillRect" && c.fillStyle === "rgba(26, 115, 232, 0.12)")).toBe(true);
  });

  it("Cmd/Ctrl+A in a table of the layout: its data, then the whole table, then the sheet", async () => {
    const table = { name: "T", range: { firstRow: 0, firstCol: 0, lastRow: 2, lastCol: 1 }, headerRows: 1, totalsRows: 0 };
    const { viewer, container } = mount({}, { name: "S", cells: SHEET.cells.slice(0, 6), layout: { tables: [table] } });
    await settle();
    viewer.select(1, 1);
    key(container, "a", { metaKey: true });
    await settle();
    expect(viewer.getSelection().range).toBe("A2:B3");
    key(container, "a", { metaKey: true });
    await settle();
    expect(viewer.getSelection().range).toBe("A1:B3");
    key(container, "a", { metaKey: true });
    await settle();
    expect(viewer.getSelection().range).toBe("A1:XFD1048576");
  });

  it("Ctrl+Space and Shift+Space in a table of the layout, and outside it", async () => {
    const table = { name: "T", range: { firstRow: 0, firstCol: 0, lastRow: 2, lastCol: 1 }, headerRows: 1, totalsRows: 0 };
    const { viewer, container } = mount({}, { name: "S", cells: SHEET.cells.slice(0, 6), layout: { tables: [table] } });
    await settle();
    viewer.select(1, 1);
    const seen: string[] = [];
    for (let i = 0; i < 3; i++) {
      key(container, " ", { ctrlKey: true });
      seen.push(viewer.getSelection().range);
    }
    expect(seen).toEqual(["B2:B3", "B1:B3", "B1:B1048576"]);
    viewer.select(1, 1);
    key(container, " ", { shiftKey: true });
    expect(viewer.getSelection().range).toBe("A2:B2");
    key(container, " ", { shiftKey: true });
    expect(viewer.getSelection().range).toBe("A2:XFD2");
    viewer.select(5, 4);
    key(container, " ", { ctrlKey: true });
    expect(viewer.getSelection().range).toBe("E1:E1048576");
  });

  it("Cmd/Ctrl+A selects the current region, then the sheet; copy writes TSV of the shown text", async () => {
    const { viewer, container } = mount({}, { name: "S", cells: SHEET.cells.slice(0, 6) });
    await settle();
    const writeText = vi.fn(() => Promise.resolve());
    vi.stubGlobal("navigator", { clipboard: { writeText } });
    viewer.select(1, 1);
    key(container, "a", { metaKey: true });
    await settle();
    expect(viewer.getSelection().range).toBe("A1:B3");
    key(container, "c", { ctrlKey: true });
    expect(writeText).toHaveBeenCalledWith('Tên\tSố\ntáo\t12\n"lê\tđỏ"\t7');
    // A second time: the whole sheet; the copy stops at the used range.
    key(container, "a", { metaKey: true });
    await settle();
    expect(viewer.getSelection().range).toBe("A1:XFD1048576");
    expect(viewer.getSelectionText()).toBe('Tên\tSố\ntáo\t12\n"lê\tđỏ"\t7');
    // The corner (selectAll) keeps the active cell: an arrow moves from it.
    viewer.select(1, 1);
    viewer.selectAll();
    expect(viewer.getSelection().range).toBe("A1:XFD1048576");
    key(container, "ArrowRight");
    expect(viewer.getSelection().range).toBe("C2");

    // Without the async clipboard the copy event carries it.
    vi.stubGlobal("navigator", {});
    viewer.select(1, 0, 1, 1);
    const data = new Map<string, string>();
    const ev = new Event("copy", { bubbles: true, cancelable: true }) as ClipboardEvent;
    Object.defineProperty(ev, "clipboardData", { value: { setData: (t: string, v: string) => data.set(t, v) } });
    container.dispatchEvent(ev);
    expect(data.get("text/plain")).toBe("táo\t12");
    expect(ev.defaultPrevented).toBe(true);
  });

  it("arrows, PageDown, Home and End move the selection and scroll it into view", async () => {
    const { viewer, container } = mount();
    await settle();
    viewer.select(0, 0);
    key(container, "ArrowDown");
    key(container, "ArrowRight");
    expect(viewer.getSelection().range).toBe("B2");
    key(container, "ArrowDown", { shiftKey: true });
    expect(viewer.getSelection().range).toBe("B2:B3");
    // A plain move starts from the active cell (B2), not the range's far end.
    key(container, "End");
    expect(viewer.getSelection().range).toBe("D2");
    key(container, "Home");
    expect(viewer.getSelection().range).toBe("A2");
    key(container, "PageDown");
    const row = Number(viewer.getSelection().range.slice(1));
    expect(row).toBeGreaterThan(10);
    key(container, "End", { ctrlKey: true });
    expect(viewer.getSelection().range).toBe("D301");
    expect(viewer.element.scrollTop).toBeGreaterThan(5000);
  });

  it("find without findCells searches the loaded tiles only; next and previous wrap; clear removes marks", async () => {
    const { viewer } = mount();
    await settle();
    const r = await viewer.find("T");
    expect(r).toEqual({ total: 2, current: 0, loadedOnly: true });
    expect(viewer.findNext().current).toBe(1);
    expect(viewer.findNext().current).toBe(0);
    expect(viewer.findPrev().current).toBe(1);
    await settle();
    expect(calls.some((c) => c.op === "fillRect" && c.fillStyle === "rgba(255, 204, 0, 0.60)")).toBe(true);
    expect((await viewer.find("tên", { caseSensitive: true })).total).toBe(0);
    expect((await viewer.find("táo", { wholeCell: true })).total).toBe(1);
    // Row 300 is not loaded yet.
    expect((await viewer.find("xa")).total).toBe(0);
    viewer.clearFind();
    calls.length = 0;
    await settle();
    expect(viewer.findNext()).toEqual({ total: 0, current: -1, loadedOnly: false });
  });

  it("find with findCells searches the whole sheet, reveals the match and aborts a replaced search", async () => {
    const signals: AbortSignal[] = [];
    const findCells = vi.fn((q: string, _o: unknown, signal: AbortSignal) => {
      signals.push(signal);
      return Promise.resolve(q === "xa" ? ([[300, 3]] as Array<[number, number]>) : []);
    });
    const { viewer } = mount({ findCells });
    await settle();
    const first = viewer.find("zz");
    const r = await viewer.find("xa");
    expect(await first).toEqual({ total: 0, current: -1, loadedOnly: false });
    expect(signals[0].aborted).toBe(true);
    expect(r).toEqual({ total: 1, current: 0, loadedOnly: false });
    expect(viewer.element.scrollTop).toBeGreaterThan(250 * 20);
    await settle();
    expect(texts(calls)).toContain("xa");
  });

  it("find reveals smoothly unless reduced motion is asked for", async () => {
    const findCells = () => Promise.resolve([[300, 3]] as Array<[number, number]>);
    const { viewer } = mount({ findCells });
    await settle();
    const scrollTo = vi.fn();
    viewer.element.scrollTo = scrollTo as never;
    await viewer.find("xa");
    expect(scrollTo).toHaveBeenCalledWith(expect.objectContaining({ behavior: "smooth" }));
    reduce = true;
    viewer.element.scrollTop = 0;
    scrollTo.mockClear();
    await viewer.find("xa");
    expect(scrollTo).not.toHaveBeenCalled();
    expect(viewer.element.scrollTop).toBeGreaterThan(0);
  });

  it("setZoom scales the spacer and keeps the top-left cell; scrollToCell scrolls there", async () => {
    const { viewer, scroll } = mount();
    await settle();
    const spacer = viewer.element.firstElementChild as HTMLElement;
    const h1 = parseFloat(spacer.style.height);
    scroll(400);
    const zooms: number[] = [];
    viewer.addEventListener("zoomchange", (e) => zooms.push((e as CustomEvent<{ zoom: number }>).detail.zoom));
    viewer.setZoom(2);
    expect(zooms).toEqual([2]);
    expect(parseFloat(spacer.style.height)).toBe(h1 * 2);
    expect(viewer.element.scrollTop).toBe(800);
    viewer.setZoom(99);
    expect(viewer.zoom()).toBe(4);
    viewer.setZoom(1);
    viewer.scrollToCell(200, 0);
    expect(viewer.element.scrollTop).toBeGreaterThan(180 * 20);
  });

  it("uses the sheet's saved zoom unless the host sets one", async () => {
    const { viewer } = mount({}, { ...SHEET, layout: { zoom: 150 } });
    expect(viewer.zoom()).toBe(1.5);
    const other = mount({ zoom: 0.5 }, { ...SHEET, layout: { zoom: 150 } });
    expect(other.viewer.zoom()).toBe(0.5);
  });

  it("reset switches sheets: aborts fetches, drops tiles, selection and find, and scrolls to the top", async () => {
    const { viewer, fetches, scroll, wb } = mount({}, SHEET, true);
    await settle();
    viewer.select(1, 1);
    scroll(100);
    const sel: string[] = [];
    viewer.addEventListener("selectionchange", (e) => sel.push((e as CustomEvent<GridSelectionChangeDetail>).detail.range));
    viewer.reset({ ...wb.layout("S"), lastRow: 5 });
    expect(fetches.every((f) => f.signal.aborted)).toBe(true);
    expect(sel).toEqual([""]);
    expect(viewer.element.scrollTop).toBe(0);
    await settle();
    expect(fetches.length).toBeGreaterThan(1);
    expect(viewer.canvas.getAttribute("aria-rowcount")).toBe("6");
  });

  it("updateLayout grows a partial layout in place, then refetches tiles of the complete one without a blank frame", async () => {
    const sheet: FakeSheet = { ...SHEET, cells: [...SHEET.cells, { row: 120, col: 0, value: "gần" }, { row: 130, col: 0, value: "sau" }] };
    const partial = { ...fakeWorkbook([sheet]).layout("S"), lastRow: 100, complete: false, rowsRead: 101 };
    const { viewer, fetches, scroll, wb } = mount({ layout: partial }, sheet, true);
    await settle();
    expect(viewer.canvas.getAttribute("aria-rowcount")).toBe("101");
    scroll(2300);
    await settle();
    for (const f of fetches.splice(0)) f.resolve();
    await settle();
    viewer.select(120, 0);
    const blocks = () => fetches.map((f) => `${f.rows[0]}-${f.rows[1]}`);

    // More rows read: block 128.. was cut at row 131 and is asked again, the others are kept.
    viewer.updateLayout({ ...wb.layout("S"), lastRow: 300, complete: false, rowsRead: 301 });
    await settle();
    expect(viewer.element.scrollTop).toBe(2300);
    expect(viewer.getSelection().range).toBe("A121");
    expect(viewer.canvas.getAttribute("aria-rowcount")).toBe("301");
    expect(blocks()).toEqual(["128-192"]);
    for (const f of fetches.splice(0)) f.resolve();
    await settle();

    // The complete layout: every tile on screen is fetched again, the old ones painted meanwhile.
    viewer.updateLayout({ ...wb.layout("S"), complete: true, rowsRead: null });
    calls.length = 0;
    await settle();
    expect(blocks().sort()).toEqual(["128-192", "64-128"]);
    expect(texts(calls)).toContain("gần");
    for (const f of fetches.splice(0)) f.resolve();
    await settle();
    expect(viewer.element.scrollTop).toBe(2300);
  });

  it("does no work while idle and nothing after destroy", async () => {
    const { viewer, container, fetches, scroll } = mount({}, SHEET, true);
    await settle();
    expect(frames.length).toBe(0);
    scroll(20);
    scroll(40);
    expect(frames.length).toBe(1);
    await settle();
    viewer.destroy();
    expect(fetches.every((f) => f.signal.aborted)).toBe(true);
    expect(container.children.length).toBe(0);
    expect(viewer.canvas.width).toBe(0);
    scroll(500);
    expect(frames.length).toBe(0);
    expect(dprListeners.length).toBe(0);
  });

  it("bench: decode and paint of one 64 × 32 tile (logged, not asserted)", async () => {
    const cells = [];
    for (let r = 0; r < 64; r++) for (let c = 0; c < 32; c++) cells.push({ row: r, col: c, value: (r * 32 + c) % 3 ? r * c + 0.5 : `t${r}-${c}` });
    const { decodeTile } = await import("./tileCodec.js");
    const { SheetGeometry } = await import("./geometry.js");
    const { tileCellSource } = await import("./cellSource.js");
    const { MeasureCache } = await import("./textLayout.js");
    const { paintFrame } = await import("./paintGrid.js");
    const { LIGHT_PALETTE } = await import("./paintCells.js");
    const wb = fakeWorkbook([{ name: "B", cells }]);
    const bytes = wb.tile("B", 0, 0, 64, 32);
    const geo = SheetGeometry.fromLayout(wb.layout("B"));
    const { ctx } = recordingContext();
    const measure = new MeasureCache(ctx, 50_000, true);
    const t0 = performance.now();
    const tile = decodeTile(bytes);
    const t1 = performance.now();
    const stats = paintFrame(ctx, { geo, view: { width: 32 * 64 + 40, height: 64 * 20 + 20, scrollLeft: 0, scrollTop: 0 }, dpr: 2, source: tileCellSource(() => tile, 32), measure, palette: LIGHT_PALETTE });
    const t2 = performance.now();
    console.log(`grid bench: ${bytes.byteLength} B tile, decode ${(t1 - t0).toFixed(2)} ms, paint ${(t2 - t1).toFixed(2)} ms (${stats.cells} cells, ${stats.texts} texts)`);
    expect(stats.cells).toBe(64 * 32);
  });
});
