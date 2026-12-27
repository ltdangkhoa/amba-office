/**
 * Find in the canvas grid: the canvas never filters rows, so a query lists the matching cells
 * (sheet coordinates, row-major) and next/previous jump to them. The host searches the whole sheet
 * as the grid shows it (`SheetSearchPort`: shown text and formulas), so the grid never holds the
 * workbook as JSON. One search runs at a time; typing while it runs searches only the latest query
 * once it is back.
 *
 * The host search comes a page at a time (the first page small, then larger ones, up to the cap)
 * under a search id. A new query, another sheet or version and closing the bar cancel the running
 * search in the host, so the next one starts at once; closing the bar also frees what the host's
 * finder keeps.
 *
 * With `searchPage` (`hostFindPages`) the core shows the first page at once and reads
 * "N+" while pages are left; the rest load in the background, one page after the other, up to
 * the cap (Enter past the loaded hits fetches further pages itself).
 *
 * ⌘F / Ctrl+F opens the floating find bar (hidden until asked for) and focuses its box with the
 * previous query selected, as Excel's Find does; Escape (or ✕) closes it and returns the focus to
 * the grid.
 *
 * The state machine lives in amba-office-render's headless `createCellFind`; this composable
 * supplies the host search, keeps the box's focus and the scope watch, and mirrors the state into
 * Vue refs.
 */
import { computed, nextTick, onScopeDispose, ref, shallowRef, watch } from "vue";
import { cellsOfFlat, createCellFind, findTotalText, type FindAnswer, type FindPageAnswer, type GridCell } from "amba-office-render";
import type { FindMarks, OfficeLocale } from "amba-office-render";
import type { SheetFileInfo, SheetSearchPort } from "./sheetEditPorts";

/** The first page's cells (shown while the rest is searched), later pages' and the cap ("N+" past it). */
export const FIND_FIRST_PAGE = 1000;
export const FIND_PAGE = 5000;
export const FIND_MAX = 20000;

/** A page search the host can stop (`searchPage` of `useSheetFind`). */
export type HostPageSearch = ((query: string, from: unknown, signal: AbortSignal) => Promise<FindPageAnswer>) & {
  /** `release`: the bar closed, the host drops what its finder keeps (pages stop on their signal). */
  cancel: (release?: boolean) => void;
};

/**
 * `useSheetFind`'s page search through the host (`SheetSearchPort`): the first
 * page `FIND_FIRST_PAGE` cells, later ones `FIND_PAGE`, cut to end exactly at `FIND_MAX`. Each search (one `AbortSignal`) runs
 * under its own id; its abort cancels it in the host. `oneShot` answers instead while it gives
 * a search (the replace row's options): one page, a capped answer kept as "N+".
 */
export function hostFindPages(
  o: { file: Pick<SheetFileInfo, "has">; search: SheetSearchPort; sheetName: () => string | undefined; locale: () => OfficeLocale },
  oneShot: () => ((query: string) => Promise<FindAnswer>) | null = () => null,
): HostPageSearch {
  const ids = new WeakMap<AbortSignal, string>();
  /** Cells each search has loaded: the pages stop exactly at the cap, then go on past it only when asked (Enter). */
  const loaded = new WeakMap<AbortSignal, number>();
  let seq = 0;
  const stop = (id: string, release: boolean) => {
    try {
      void o.search.cancel(id, release).catch(() => {});
    } catch {
      // No host (tests): nothing runs.
    }
  };
  const page = async (query: string, from: unknown, signal: AbortSignal): Promise<FindPageAnswer> => {
    const whole = oneShot();
    if (whole) {
      // A capped one-shot answer: its "next page" fails, so the count stays "N+".
      if (from !== null) throw new Error("capped");
      const r = await whole(query);
      return { cells: r.cells, next: r.truncated ? "capped" : null };
    }
    if (!o.file.has()) return { cells: [], next: null };
    let id = ids.get(signal);
    if (!id) {
      const own = `find-${Date.now().toString(36)}-${++seq}`;
      id = own;
      ids.set(signal, own);
      signal.addEventListener("abort", () => stop(own, false), { once: true });
    }
    const have = from === null ? 0 : (loaded.get(signal) ?? 0);
    const limit = from === null ? FIND_FIRST_PAGE : have < FIND_MAX ? Math.min(FIND_PAGE, FIND_MAX - have) : FIND_PAGE;
    const r = await o.search.find(o.sheetName() ?? null, query, o.locale(), { from: from as [number, number] | null, limit, searchId: id });
    if (signal.aborted) throw new Error("cancelled");
    loaded.set(signal, have + r.cells.length / 2);
    // The full scan (CSV) answers one capped page: kept as "N+".
    return { cells: cellsOfFlat(r.cells), next: r.next ?? (r.truncated ? "capped" : null) };
  };
  const cancel = (release = false) => {
    if (release) stop("", true);
  };
  return Object.assign(page, { cancel });
}

export function useSheetFind(o: {
  /** Searches the shown sheet for a (non-empty, trimmed) query. */
  search?: (query: string) => Promise<FindAnswer>;
  /** Searches a page at a time (`hostFindPages`); used instead of `search` when given. */
  searchPage?: HostPageSearch;
  /** The shown sheet and file version: a change searches again. */
  scope: () => string;
  active: () => GridCell;
  go: (c: GridCell) => void;
  focusGrid: () => void;
  /** Ctrl+H / ⇧⌘H in the find box. */
  onReplace?: () => void;
  /** Escape in the find box (the replace row closes). */
  onClose?: () => void;
  /** Stops the running host search: a new query or scope; `true` when the bar closes. */
  cancel?: (release?: boolean) => void;
}) {
  const input = ref<HTMLInputElement | null>(null);
  const core = createCellFind({
    ...o,
    selectInput: () => input.value?.select(),
    onClose: () => {
      o.cancel?.(true);
      o.onClose?.();
    },
  });
  // The core's state, mirrored: a new object after every change. A new query stops the
  // search still running for the old one, so the core's next search starts at once.
  const mirror = shallowRef(core.state());
  core.onChange((s) => {
    if (s.query !== mirror.value.query) o.cancel?.();
    mirror.value = s;
    if (o.searchPage && s.truncated && s.matches.length < FIND_MAX) setTimeout(loadRest, 0);
  });
  /** Pages: loads the rest of the search after its first page, up to the cap ("N+" past it). */
  let loading = false;
  async function loadRest() {
    if (loading) return;
    loading = true;
    try {
      while (core.state().truncated && core.matches().length < FIND_MAX && (await core.more()));
    } finally {
      loading = false;
    }
  }

  const query = computed({ get: () => mirror.value.query, set: (q: string) => core.setQuery(q) });
  /** The floating find bar is shown. */
  const shown = computed(() => mirror.value.shown);
  const index = computed({ get: () => mirror.value.index, set: (i: number) => core.setIndex(i) });
  const matches = computed<GridCell[]>(() => mirror.value.matches as GridCell[]);
  const truncated = computed(() => mirror.value.truncated);

  watch(o.scope, () => {
    o.cancel?.();
    core.rescope();
  });
  // The viewer closed: the host drops its find copy of the file.
  onScopeDispose(() => o.cancel?.(true));
  const marks = computed<FindMarks | null>(() => (mirror.value.matches.length ? { matches: mirror.value.matches, current: mirror.value.index } : null));

  /** Shows the bar and focuses the find box, the previous query selected; `text` (from a menu) replaces it. */
  function open(text?: string) {
    core.open(text);
    const focus = () => {
      input.value?.focus();
      input.value?.select();
    };
    if (input.value) focus();
    else void nextTick(focus);
  }

  /** Keys in the find box: Enter / Shift+Enter jump, Escape clears it and goes back to the grid. */
  const onKey = (e: KeyboardEvent) => void core.handleKey(e);

  /** The count as shown: "20000+" when the host stopped at its cap. */
  const total = computed(() => findTotalText(mirror.value.matches.length, mirror.value.truncated));

  /** No query and no marks any more, and the host's finder is free. The bar and the focus stay as they are. */
  function clear() {
    core.setQuery("");
    o.cancel?.(true);
  }

  return { clear, query, shown, index, matches, truncated, total, marks, input, open, close: core.close, onKey, refresh: core.refresh, next: core.next, prev: core.prev };
}
