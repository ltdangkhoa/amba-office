/**
 * AutoFilter of a grid, headless, Excel-like. The host reads the sheet's filters
 * (`transport.readFilters`: its own `<autoFilter>` and its Excel tables'; the host calls
 * `refresh()` for every file version, so a file that already has one shows its buttons) and
 * writes every change as one owner write (`transport.filter`): on (the header row of the
 * selection or the current region), off, or one column's values or rule; rows that do not pass
 * are hidden through the sheet's hidden rows.
 *
 * - Ctrl+Shift+L / ⌘⇧L and the right-click entry toggle the filter: in an Excel table its own
 *   filter buttons, elsewhere the sheet's filter. A sheet shows the buttons of every filter it has;
 *   until they are read, the tables of the layout (option `tables`) with `autoFilter` show theirs.
 * - Each header cell of a filter has a ▾ button (`filterButtons`; a funnel on a filtered column)
 *   that opens the column's popover: sort A→Z / Z→A over the filter range (through the sort's
 *   `run`), the checklist of the column's shown values with blanks, or a rule (custom, top 10,
 *   dynamic; `filterRule`).
 *
 * One undo step per change: undo reverts the write's revision, redo writes it again.
 *
 * Framework-free: the filters and the open popover are plain state announced through
 * `onChange`; menu labels and notices are keys for the host to translate; the popover's DOM is
 * the host's.
 */
import type { OfficeLocale } from "./numberLocale.js";
import { busyNow } from "./busyNow.js";
import type { Box, CellRect, ViewState } from "../grid/geometry.js";
import type { AutoFilterState, AutoFilterTransport, FilterAction, FilterColumn, FilterDateGroup, FilterDay, FilterIcon, FilterRule, FilterValues, SheetFiltersState, SheetRange } from "./editTransport.js";
import type { EditWriter } from "./pasteFlow.js";
import { sortFilterRefusalKey, type SortFilterRefusalKey, type SortSpec } from "./sortRange.js";
import { cellsPlace, placeHolds, placeLostKey, type PlaceLostKey, type WritePlace } from "./writePlace.js";

/** One filter of the sheet: its own, or an Excel table's (`table`). */
export interface ActiveFilter extends AutoFilterState {
  table?: string;
}

/** The filter the active cell's toggle works on: its Excel table's (on or not), else the sheet's. */
export interface FilterTarget {
  table?: string;
  filter: ActiveFilter | null;
}

/** The ▾ button of one header cell. */
export interface FilterButton {
  col: number;
  box: Box;
  /** The column filters (a funnel). */
  filtered: boolean;
  /** The Excel table whose own filter it is; none for the sheet's filter. */
  table?: string;
  /** Unique per filter and column. */
  key: string;
}

/** The open popover of one column. */
export interface FilterPopoverState {
  col: number;
  key: string;
  table?: string;
  /** The filter's range, header row first (the popover's sort works on it). */
  range: SheetRange;
  box: Box;
  /** Null while the values load. */
  values: FilterValues | null;
  /** The values ticked when it opened (every value when the column does not filter). */
  checked: string[];
  /** The days of `values.days` ticked when it opened, as `2026-10-03`. */
  checkedDays: string[];
  blankChecked: boolean;
  /** The column has a criterion the editor does not change (icon). */
  other: boolean;
  filtered: boolean;
  /** The column's filter, if it has one. */
  column: FilterColumn | null;
}

/** The AutoFilter's state; a new object after every change. */
export interface AutoFilterModelState {
  /** Every filter of the shown sheet; null before a read, after a failed one, or off. */
  readonly sheetFilters: SheetFiltersState | null;
  readonly popover: FilterPopoverState | null;
}

/** The key of a filter's button: unique per filter (the table, or none) and column. */
export const filterKey = (table: string | undefined, col: number): string => `${table ?? ""}:${col}`;

/** Every filter of the sheet that is on: the sheet's first, then the tables' in order. */
export function activeFilters(s: SheetFiltersState | null): ActiveFilter[] {
  if (!s) return [];
  const out: ActiveFilter[] = s.sheet ? [s.sheet] : [];
  for (const t of s.tables) if (t.filter) out.push({ ...t.filter, table: t.name });
  return out;
}

/** The filter the toggle at `active` works on: the Excel table holding the cell, else the sheet's. */
export function filterTarget(s: SheetFiltersState | null, active: { row: number; col: number }): FilterTarget {
  const t = s?.tables.find((x) => active.row >= x.range.firstRow && active.row <= x.range.lastRow && active.col >= x.range.firstCol && active.col <= x.range.lastCol);
  if (t) return { table: t.name, filter: t.filter ? { ...t.filter, table: t.name } : null };
  return { filter: s?.sheet ?? null };
}

/** A table of the layout as its filter buttons need it (a `SheetTable` fits). */
export interface LayoutFilterTable {
  name: string;
  range: CellRect;
  headerRows: number;
  totalsRows: number;
  autoFilter?: boolean;
  filteredCols?: number[];
}

/**
 * The filters of the layout's tables that show their buttons (`autoFilter`, a header row): the
 * table's header and data rows (no totals row), its filtered columns as funnels. The buttons
 * show before (or without) a read of the sheet's filters; the popover reads the real ones.
 */
export function layoutTableFilters(tables: readonly LayoutFilterTable[] | null | undefined): ActiveFilter[] {
  const out: ActiveFilter[] = [];
  for (const t of tables ?? []) {
    if (!t.autoFilter || t.headerRows < 1) continue;
    const lastRow = Math.max(t.range.firstRow, t.range.lastRow - Math.max(0, t.totalsRows));
    const range = { firstRow: t.range.firstRow, lastRow, firstCol: t.range.firstCol, lastCol: t.range.lastCol };
    const columns = (t.filteredCols ?? []).filter((c) => c >= range.firstCol && c <= range.lastCol).map((c) => ({ col: c, values: [], blank: false, other: true }));
    out.push({ range, columns, table: t.name });
  }
  return out;
}

/** How many filters of the sheet are on. */
export function filterCount(s: SheetFiltersState): number {
  return (s.sheet ? 1 : 0) + s.tables.filter((x) => x.filter).length;
}

/** The geometry the buttons need (a `SheetGeometry` fits). */
export interface FilterGeometry {
  boxes(rect: CellRect, v: ViewState): Box[];
  /**
   * The paint regions in view, each with its first and last column (`c0`, `c1`). The buttons
   * are looked for in those columns only, so a filter range out to the last column (XFD)
   * costs the columns on screen, not 16 384 box lookups. Absent: every column of the range.
   */
  regions?(v: ViewState): ReadonlyArray<{ c0: number; c1: number }>;
}

/** The columns of `first..=last` in view: the union of the regions' column spans, ascending. */
function columnsInView(geo: FilterGeometry, view: ViewState, first: number, last: number): number[] {
  if (!geo.regions) {
    const out: number[] = [];
    for (let c = first; c <= last; c++) out.push(c);
    return out;
  }
  const cols = new Set<number>();
  for (const r of geo.regions(view)) {
    for (let c = Math.max(first, r.c0); c <= Math.min(last, r.c1); c++) cols.add(c);
  }
  return [...cols].sort((a, b) => a - b);
}

/** The ▾ buttons on screen: one per header cell of every filter wider than 4 px. */
export function filterButtons(geo: FilterGeometry | null, view: ViewState, filters: readonly ActiveFilter[]): FilterButton[] {
  if (!geo) return [];
  const out: FilterButton[] = [];
  for (const s of filters) {
    for (const col of columnsInView(geo, view, s.range.firstCol, s.range.lastCol)) {
      const b = geo.boxes({ firstRow: s.range.firstRow, lastRow: s.range.firstRow, firstCol: col, lastCol: col }, view)[0];
      if (b && b.width > 4) out.push({ col, box: b, filtered: s.columns.some((c) => c.col === col), table: s.table, key: filterKey(s.table, col) });
    }
  }
  return out;
}

/**
 * What the popover ticks for the column filter `own` over its shown `values`: the values that
 * pass, and the blanks. A column without a filter, with a criterion the editor does not change,
 * or with a rule ticks everything. Values compare trimmed and case-insensitively.
 */
export function filterChecks(values: FilterValues, own: FilterColumn | null | undefined): { checked: string[]; checkedDays: string[]; blankChecked: boolean } {
  const rule = !!(own?.color || own?.icon || own?.custom || own?.top10 || own?.dynamic);
  const pass = (v: string) => !own || own.other || rule || own.values.some((x) => x.trim().toLowerCase() === v.trim().toLowerCase());
  const dayPasses = ({ day, text }: FilterDay) => pass(text) || !!own?.dates?.some((g) => inGroup(day, g));
  return { checked: values.items.filter(pass), checkedDays: (values.days ?? []).filter(dayPasses).map((d) => d.day), blankChecked: !own || own.other || rule || own.blank };
}

/** Whether some of `day` (`2026-10-03`) is in `group`. */
function inGroup(day: string, group: FilterDateGroup): boolean {
  const [year, month, date] = day.split("-").map(Number);
  return group.year === year && (group.month === undefined || (group.month === month && (group.day === undefined || group.day === date)));
}

/** The `picked` days as a file keeps them: a year or month whose listed days are all picked is one group. */
export function filterDateGroups(days: readonly FilterDay[], picked: readonly string[]): FilterDateGroup[] {
  const on = new Set(picked);
  const whole = (prefix: string) => days.every((d) => !d.day.startsWith(prefix) || on.has(d.day));
  const out = new Map<string, FilterDateGroup>();
  for (const { day } of days) {
    if (!on.has(day)) continue;
    const [year, month, date] = day.split("-").map(Number);
    const [y, m] = [day.slice(0, 5), day.slice(0, 8)];
    if (out.has(y) || out.has(m)) continue;
    if (whole(y)) out.set(y, { year });
    else if (whole(m)) out.set(m, { year, month });
    else out.set(day, { year, month, day: date });
  }
  return [...out.values()];
}

/** The parts of a key event the filter key reads (a DOM `KeyboardEvent` fits). */
export interface AutoFilterKey {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
  /** The key is held: a refused action says so once, not at every repeat. */
  repeat?: boolean;
}

/** Ctrl+Shift+L / ⌘⇧L (no ⌥). */
export function isFilterToggleKey(e: AutoFilterKey): boolean {
  return (e.ctrlKey || e.metaKey) && e.shiftKey && !e.altKey && e.key.toLowerCase() === "l";
}

/** The notices the AutoFilter reports; `canvas_edit_failed` comes with `{ error }`, the refusals with `warn`. */
export type AutoFilterNoticeKey =
  | "canvas_filter_turned_on"
  | "canvas_filter_turned_off"
  | "canvas_filter_applied"
  | "canvas_filter_cleared"
  | "canvas_filter_all_cleared"
  | "canvas_filter_reapplied"
  | "canvas_edit_failed"
  | "canvas_edit_busy_notice"
  | PlaceLostKey
  | SortFilterRefusalKey;

/** The menu labels' keys. */
export type AutoFilterMenuKey = "canvas_filter_on" | "canvas_filter_off" | "canvas_filter_by_cell" | "canvas_filter_reapply" | "canvas_filter_clear_all";

/** A right-click entry; the host translates `labelKey`. */
export interface AutoFilterMenuEntry {
  id: "filter-toggle" | "filter-by-cell" | "filter-reapply" | "filter-clear-all";
  labelKey: AutoFilterMenuKey;
  icon: string;
  disabled: boolean;
  run(): void;
}

export interface AutoFilterOptions {
  transport: AutoFilterTransport;
  writer: EditWriter;
  /** The popover's sort: a sort's `run` (`createSortRange`). */
  sort: { run(spec: SortSpec, at?: WritePlace): Promise<boolean> };
  /** The sheet shown. */
  sheetName: () => string | undefined;
  /** What the file is now (`WritePlaceOptions.fileMark`): a change refuses a write that waited. */
  fileMark?: () => string;
  /** How often this session moved cells of a sheet (`WritePlaceOptions.cellsMoved`). */
  cellsMoved?: (sheet: string) => number;
  /** The viewer's language: the values are read and written in it. */
  locale: () => OfficeLocale;
  /** The file version shown; no read without one. */
  fileVersion: () => string | undefined;
  /** The selection a filter turned on starts from. */
  selection: () => CellRect;
  /** The active cell: the toggle works on its Excel table, else the sheet. */
  active: () => { row: number; col: number };
  /** Whether the host can reach the file now (reads are made only then). Default: always. */
  hasFile?: () => boolean;
  /** Whether the file may be edited at all (no filters read, no entries or keys otherwise). */
  editable: () => boolean;
  /** Read-only for now (another writer at work, a refused write's pause). */
  readOnly: () => boolean;
  /** A cell editor is open. */
  editing: () => boolean;
  /** A write is saving. */
  saving: () => boolean;
  /** `warn`: the notice is a refusal or a failure. */
  notify: (key: AutoFilterNoticeKey, params?: Record<string, string | number>, warn?: boolean) => void;
  /**
   * The layout's tables (`SheetLayoutJson.tables`): while the sheet's filters are not read yet
   * (or their read failed) in an editable file, the tables with `autoFilter` show their buttons
   * from it (`layoutTableFilters`). Absent: buttons only after a read.
   */
  tables?: () => readonly LayoutFilterTable[] | null | undefined;
}

export interface AutoFilter {
  state(): AutoFilterModelState;
  /** Calls `fn` after every state change; returns the unsubscribe. */
  onChange(fn: (s: AutoFilterModelState) => void): () => void;
  /** Reads the shown sheet's filters again (call it when the file, its version, the sheet or `editable` changes). */
  refresh(): Promise<void>;
  /** Every filter of the sheet that is on. */
  filters(): ActiveFilter[];
  /** The filter the active cell's toggle works on. */
  target(): FilterTarget;
  /** Whether a change may run now (editable, not read-only, no editor open, no write saving). */
  canEdit(): boolean;
  /** Turns the target filter on (header row of the selection or region, or the active cell's table) or off. */
  toggle(): Promise<boolean>;
  /** Opens the popover of button `b`; closes it when it is already open there. */
  openFor(b: Pick<FilterButton, "col" | "key" | "table" | "box">): Promise<void>;
  /** Closes the popover. */
  close(): void;
  /** Cells moved, here or outside: a popover whose column may lie elsewhere closes, with its notice. */
  cellsChanged(): void;
  /** The popover's OK: `values`, the days of `days` (and blanks) pass; every value ticked (`all`) clears the column. */
  apply(values: string[], blank: boolean, all: boolean, days?: string[]): Promise<boolean>;
  /** The rule form's OK: the column passes `rule` (custom, top 10 or dynamic). */
  applyRule(rule: FilterRule): Promise<boolean>;
  /** Rows pass by a colour of the popover's `values.fills` (`cell`) or `values.inks`. */
  applyColor(cell: boolean, color: string): Promise<boolean>;
  /** Rows pass by an icon of the popover's `values.icons`. */
  applyIcon(icon: FilterIcon): Promise<boolean>;
  /** Clears the popover column's filter. */
  clear(): Promise<boolean>;
  /** Clears every column of the target filter; the filter stays on. */
  clearAll(): Promise<boolean>;
  /** Evaluates the target filter again on the values the cells have now. */
  reapply(): Promise<boolean>;
  /** Filters the active cell's column by what the cell shows; turns a filter on where there is none. */
  filterByCell(): Promise<boolean>;
  /** A→Z / Z→A from the popover: the filter's rows by its column, header row kept. */
  sortBy(descending: boolean): Promise<boolean>;
  /** Ctrl+Shift+L / ⌘⇧L; true when handled (the host then prevents the default). */
  handleKey(e: AutoFilterKey): boolean;
  /**
   * The right-click entries; none when the file is not editable. Apply again and clear all are
   * there while a column filters.
   */
  menu(): AutoFilterMenuEntry[];
  /** Stops a read in flight from landing (the host is going away). */
  dispose(): void;
}

export function createAutoFilter(o: AutoFilterOptions): AutoFilter {
  let s: AutoFilterModelState = { sheetFilters: null, popover: null };
  /** Where the open popover's writes go: a new object for every opening. */
  let popoverAt: WritePlace | undefined;
  const listeners = new Set<(s: AutoFilterModelState) => void>();
  function set(patch: Partial<AutoFilterModelState>) {
    s = { ...s, ...patch };
    for (const fn of listeners) fn(s);
  }

  const hasFile = () => o.hasFile?.() ?? true;
  const canEdit = () => o.editable() && !o.readOnly() && !o.editing() && !o.saving();
  const filters = () => (s.sheetFilters ? activeFilters(s.sheetFilters) : o.editable() ? layoutTableFilters(o.tables?.()) : []);
  const target = () => filterTarget(s.sheetFilters, o.active());

  /** The sheet's filters as the file has them now; null when they cannot be read. */
  async function read(sheet: string): Promise<SheetFiltersState | null> {
    try {
      return await o.transport.readFilters(sheet);
    } catch {
      return null;
    }
  }

  let seq = 0;
  async function refresh() {
    const mine = ++seq;
    const sheet = o.sheetName();
    if (!hasFile() || !sheet || !o.fileVersion() || !o.editable()) {
      if (s.sheetFilters !== null) set({ sheetFilters: null });
      return;
    }
    const got = await read(sheet);
    if (mine !== seq) return;
    // The popover of a column that is gone closes.
    const p = s.popover;
    const gone = p && !activeFilters(got).some((f) => f.table === p.table && p.col >= f.range.firstCol && p.col <= f.range.lastCol);
    set(gone ? { sheetFilters: got, popover: null } : { sheetFilters: got });
  }

  function refused(message: string): boolean {
    const key = sortFilterRefusalKey(message);
    if (key) o.notify(key, undefined, true);
    return !!key;
  }

  /** Writes `action` as one write and records its undo step; true when written. */
  async function write(action: FilterAction, notice: AutoFilterNoticeKey | (() => Promise<AutoFilterNoticeKey>), table?: string, at?: WritePlace): Promise<boolean> {
    if (at && !placeHolds(o, at)) {
      o.notify(placeLostKey(o, at), undefined, true);
      return false;
    }
    const sheet = at ? at.sheet : o.sheetName();
    if (!sheet || !canEdit()) {
      if (at || busyNow(o)) o.notify("canvas_edit_busy_notice");
      return false;
    }
    const locale = o.locale();
    const send = () => o.writer.send((base) => o.transport.filter(sheet, action, base, locale, table), undefined, refused);
    const res = await send();
    if (!res) return false;
    let revision = res.revisionId;
    if (revision) {
      o.writer.record({
        sheet,
        cells: [],
        replay: async (side) => {
          if (side === "before") {
            const id = revision;
            return !!(id && (await o.writer.send((base) => o.transport.revertOwnerEdit(id, base))));
          }
          const again = await send();
          if (again) revision = again.revisionId;
          return !!again;
        },
      });
    }
    o.notify(typeof notice === "function" ? await notice() : notice);
    return true;
  }

  const close = () => {
    if (s.popover) set({ popover: null });
  };

  async function toggle(): Promise<boolean> {
    close();
    const t = target();
    if (t.filter) return write({ kind: "off" }, "canvas_filter_turned_off", t.table);
    const a = o.active();
    // A cell next to an Excel table toggles the table's own filter, so "on" may turn its buttons
    // off: the notice follows the filter state the file has after the write.
    const before = filters().length;
    const sheet = o.sheetName();
    const notice = async (): Promise<AutoFilterNoticeKey> => {
      if (!hasFile() || !sheet) return "canvas_filter_turned_on";
      const after = await read(sheet);
      if (!after) return "canvas_filter_turned_on";
      return filterCount(after) < before ? "canvas_filter_turned_off" : "canvas_filter_turned_on";
    };
    return write({ kind: "on", selection: { ...o.selection() }, row: a.row, col: a.col }, notice, t.table);
  }

  async function openFor(b: Pick<FilterButton, "col" | "key" | "table" | "box">) {
    if (s.popover?.key === b.key) {
      set({ popover: null });
      return;
    }
    // A button of the layout's tables: the popover works on the filters as the file has them.
    if (!s.sheetFilters) {
      if (!o.editable()) return;
      await refresh();
    }
    const f = filters().find((x) => x.table === b.table);
    const sheet = o.sheetName();
    const col = b.col;
    if (!f || !hasFile() || !sheet) return;
    const own = f.columns.find((c) => c.col === col);
    const at = cellsPlace(o);
    popoverAt = at;
    set({ popover: { col, key: b.key, table: b.table, range: f.range, box: b.box, values: null, checked: [], checkedDays: [], blankChecked: true, other: !!own?.other, filtered: !!own, column: own ?? null } });
    let values: FilterValues | null;
    try {
      values = await o.transport.readFilterValues(sheet, col, o.locale(), b.table);
    } catch {
      values = null;
    }
    const p = s.popover;
    if (!p || popoverAt !== at) return;
    if (!values) {
      set({ popover: null });
      o.notify("canvas_edit_failed", { error: "filter values" }, true);
      return;
    }
    set({ popover: { ...p, values, ...filterChecks(values, own) } });
  }

  /** The open popover names a column: it closes once the column may lie elsewhere. */
  function cellsChanged() {
    if (!s.popover || !popoverAt || placeHolds(o, popoverAt)) return;
    close();
    o.notify(placeLostKey(o, popoverAt), undefined, true);
  }

  /** Takes the open popover (it closes) for a write on its column, where it was opened. */
  function take(): (FilterPopoverState & { at: WritePlace | undefined }) | null {
    const p = s.popover;
    close();
    return p && { ...p, at: popoverAt };
  }

  async function apply(values: string[], blank: boolean, all: boolean, days: string[] = []): Promise<boolean> {
    const p = take();
    if (!p) return false;
    if (all) return p.filtered ? write({ kind: "clear", col: p.col }, "canvas_filter_cleared", p.table, p.at) : true;
    const dates = filterDateGroups(p.values?.days ?? [], days);
    return write({ kind: "set", col: p.col, values, blank, ...(dates.length ? { dates } : {}) }, "canvas_filter_applied", p.table, p.at);
  }

  async function applyRule(rule: FilterRule): Promise<boolean> {
    const p = take();
    if (!p) return false;
    return write({ kind: "rule", col: p.col, ...rule }, "canvas_filter_applied", p.table, p.at);
  }

  async function applyColor(cell: boolean, color: string): Promise<boolean> {
    const p = take();
    return p ? write({ kind: "color", col: p.col, cell, color }, "canvas_filter_applied", p.table, p.at) : false;
  }

  async function applyIcon({ set, index }: FilterIcon): Promise<boolean> {
    const p = take();
    return p ? write({ kind: "icon", col: p.col, set, index }, "canvas_filter_applied", p.table, p.at) : false;
  }

  async function clear(): Promise<boolean> {
    const p = take();
    return p ? write({ kind: "clear", col: p.col }, "canvas_filter_cleared", p.table, p.at) : false;
  }

  async function clearAll(): Promise<boolean> {
    close();
    return write({ kind: "clearAll" }, "canvas_filter_all_cleared", target().table);
  }

  async function reapply(): Promise<boolean> {
    close();
    return write({ kind: "reapply" }, "canvas_filter_reapplied", target().table);
  }

  async function filterByCell(): Promise<boolean> {
    close();
    const { row, col } = o.active();
    return write({ kind: "cellValue", row, col }, "canvas_filter_applied", target().table);
  }

  async function sortBy(descending: boolean): Promise<boolean> {
    const p = take();
    if (!p) return false;
    return o.sort.run({ range: p.range, keyCol: p.col, descending, header: true }, p.at);
  }

  function handleKey(e: AutoFilterKey): boolean {
    if (!isFilterToggleKey(e) || !o.editable() || o.editing()) return false;
    if (busyNow(o)) {
      if (!e.repeat) o.notify("canvas_edit_busy_notice");
    } else void toggle();
    return true;
  }

  function menu(): AutoFilterMenuEntry[] {
    if (!o.editable()) return [];
    const f = target().filter;
    const a = o.active();
    const disabled = !canEdit();
    const r = f?.range;
    /** The cell is one of the rows the filter hides and shows. */
    const inRows = !r || (a.row > r.firstRow && a.row <= r.lastRow && a.col >= r.firstCol && a.col <= r.lastCol);
    const out: AutoFilterMenuEntry[] = [
      { id: "filter-toggle", labelKey: f ? "canvas_filter_off" : "canvas_filter_on", icon: f ? "mdi:filter-remove-outline" : "mdi:filter-outline", disabled, run: () => void toggle() },
      { id: "filter-by-cell", labelKey: "canvas_filter_by_cell", icon: "mdi:filter", disabled: disabled || !inRows, run: () => void filterByCell() },
    ];
    if (f?.columns.length)
      out.push(
        // A criterion the editor does not evaluate would show again the rows it hides.
        { id: "filter-reapply", labelKey: "canvas_filter_reapply", icon: "mdi:filter-cog-outline", disabled: disabled || f.columns.some((c) => c.other), run: () => void reapply() },
        { id: "filter-clear-all", labelKey: "canvas_filter_clear_all", icon: "mdi:filter-remove-outline", disabled, run: () => void clearAll() },
      );
    return out;
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    refresh,
    filters,
    target,
    canEdit,
    toggle,
    openFor,
    close,
    cellsChanged,
    apply,
    applyRule,
    applyColor,
    applyIcon,
    clear,
    clearAll,
    reapply,
    filterByCell,
    sortBy,
    handleKey,
    menu,
    dispose() {
      seq++;
    },
  };
}
