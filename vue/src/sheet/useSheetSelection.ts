/**
 * Selection and keyboard navigation of the canvas grid, in sheet coordinates
 * (0-based rows and columns). The rules live in amba-office-render's headless selection model
 * (`selectionModel`): moves that skip hidden rows and columns and treat a merge as one cell,
 * Ctrl/Cmd+arrows to the data edge (Excel's rule), Home/End, PgUp/PgDn, Tab and Enter. This
 * wrapper keeps the state in Vue refs and runs the side effects: revealing the active cell and
 * loading tiles while looking for a data edge.
 *
 * Several ranges (Excel's ⌘-click): `range` is always the last one, the one holding the
 * active cell; `extra` holds the earlier ones and `ranges` all of them. A plain move or click
 * drops the extra ranges, ⇧ extends the last one.
 *
 * Whole rows, columns and the sheet: a header click selects to the sheet's end
 * (`SHEET_ROWS - 1` / `SHEET_COLS - 1`), the corner and a second ⌘A the whole sheet; the model keeps
 * such a range as `rect`. `range` / `ranges` carry that full extent (structure edits, resize, paint
 * and format read it); `usedRange` / `usedRanges` cut it to the used range for everything that
 * walks cells (copy, stats, clear, paste, sort, filter, …), so nothing loops over 1,048,576 rows.
 */
import { computed, ref, shallowRef, type ShallowRef } from "vue";
import {
  addRect as addRectTo,
  clampToUsed,
  dataEdge as dataEdgeOf,
  moveSelection,
  selectCell,
  selectionIsRange,
  selectionKeyAction,
  selectionRange,
  selectionRanges,
  selectAll as selectAllIn,
  selectAxis as selectAxisIn,
  selectKeepingActive,
  selectRect as selectRectIn,
  selectSheet as selectSheetIn,
  toggleCell as toggleCellIn,
  type EditTable,
  type GridCell,
  type SelectionState,
} from "amba-office-render";
import type { CellRect, CellRef, SheetGeometry } from "amba-office-render";

/** `r` cut to the used range on its whole axes (a sheet without data: its first row / column). */
export function usedPart(r: CellRect, geo: { lastRow: number; lastCol: number } | null): CellRect {
  if (!geo) return r;
  return clampToUsed(r, { lastRow: Math.max(0, geo.lastRow), lastCol: Math.max(0, geo.lastCol) }) ?? { firstRow: r.firstRow, lastRow: r.firstRow, firstCol: r.firstCol, lastCol: r.firstCol };
}

export function useSheetSelection(o: {
  geometry: ShallowRef<SheetGeometry | null>;
  /** The cell's data, loading its tile when needed. */
  cellLoaded: (row: number, col: number) => Promise<CellRef | null>;
  /** Visible rows of the scrolling pane. */
  pageRows: () => number;
  /** Scrolls the cell into view. */
  reveal: (row: number, col: number) => void;
  /** Whether a cell holds a value, answered at once from a loaded tile; undefined when its tile is not loaded (⌘A then loads it). */
  filledNow?: (row: number, col: number) => boolean | undefined;
  /** The host's current region around a cell (read from the stored cells, no tiles); null: read the tiles. */
  region?: (row: number, col: number) => Promise<CellRect | null>;
  /** The shown sheet's Excel tables: ⌘A in one selects its data, then the table, then the sheet. */
  tables?: () => readonly EditTable[] | null | undefined;
  /**
   * Tab on a table's last cell: adds a table row and selects its first cell;
   * false when the file cannot (Tab then moves right as usual).
   */
  addTableRow?: (table: string, row: number, col: number) => boolean;
}) {
  const active = ref<GridCell>({ row: 0, col: 0 });
  const anchor = ref<GridCell>({ row: 0, col: 0 });
  /** The ranges picked before the last one (⌘-click), grown over merges. */
  const extra = shallowRef<CellRect[]>([]);
  /** The last range when anchor…active does not span it: whole rows / columns, the sheet, a ⌘A region. */
  const rect = shallowRef<CellRect | null>(null);
  /** Bumped by every change: a ⌘A whose tiles load meanwhile is dropped. */
  let seq = 0;

  const state = (): SelectionState => ({ active: active.value, anchor: anchor.value, extra: extra.value, rect: rect.value });
  /** Writes the fields that changed (the model keeps the others' identity), in the order the
   * old composable did: `extra` first, then the anchor and the active cell. */
  function apply(next: SelectionState, activeFirst = false) {
    seq++;
    if (next.extra !== extra.value) extra.value = next.extra;
    if ((next.rect ?? null) !== rect.value) rect.value = next.rect ?? null;
    if (activeFirst && next.active !== active.value) active.value = next.active;
    if (next.anchor !== anchor.value) anchor.value = next.anchor;
    if (!activeFirst && next.active !== active.value) active.value = next.active;
  }

  /** The selected rectangle, grown over merges. */
  const range = computed<CellRect>(() => selectionRange(o.geometry.value, { active: active.value, anchor: anchor.value, rect: rect.value }));
  const ranges = computed<CellRect[]>(() => selectionRanges(o.geometry.value, state(), range.value));
  const isRange = computed(() => selectionIsRange(o.geometry.value, state(), range.value));
  /** `range` cut to the used range: for what walks cells. */
  const usedRange = computed<CellRect>(() => usedPart(range.value, o.geometry.value));
  const usedRanges = computed<CellRect[]>(() => ranges.value.map((r) => usedPart(r, o.geometry.value)));

  /** Selects a cell (a merge selects its top-left cell); `extend` keeps the anchor and the
   * earlier ranges, else they are dropped. */
  function select(row: number, col: number, extend = false, reveal = true) {
    apply(selectCell(o.geometry.value, state(), row, col, extend), true);
    if (reveal) o.reveal(active.value.row, active.value.col);
  }

  /** Selects `r`; `keep` keeps the earlier ranges (a drag after ⌘-click, a ⌘-click on a header). */
  function selectRect(r: CellRect, keep = false) {
    apply(selectRectIn(o.geometry.value, state(), r, keep));
  }

  /** Selects `r` with its first cell active, as going to a place does. */
  function selectFrom(r: CellRect) {
    apply(selectKeepingActive(o.geometry.value, { ...state(), active: { row: r.firstRow, col: r.firstCol } }, r));
  }

  /** ⌘-click on a header: `r` becomes a new last range beside the others. */
  function addRect(r: CellRect) {
    apply(addRectTo(o.geometry.value, state(), r));
  }

  /** ⌘-click on a cell: a new one-cell range, or, on a selected cell, that cell taken out of
   * the selection (nothing when it is the only cell selected). */
  function toggleCell(row: number, col: number) {
    apply(toggleCellIn(o.geometry.value, state(), row, col));
  }

  function move(dr: number, dc: number, extend = false, n = 1) {
    apply(moveSelection(o.geometry.value, state(), dr, dc, extend, n), true);
    o.reveal(active.value.row, active.value.col);
  }

  async function hasValue(row: number, col: number): Promise<boolean> {
    const ref = await o.cellLoaded(row, col);
    return !!ref && ref.cell.value.kind !== "empty";
  }

  /** Excel's Ctrl+arrow: through a block of values to its last one, else to the next value,
   * else to the end of the sheet. */
  function dataEdge(dr: number, dc: number): Promise<GridCell> {
    return dataEdgeOf(o.geometry.value, state(), dr, dc, hasValue);
  }

  async function moveToEdge(dr: number, dc: number, extend: boolean) {
    const to = await dataEdge(dr, dc);
    select(to.row, to.col, extend);
  }

  /** The corner: the whole sheet, the active cell kept. */
  function selectSheet() {
    apply(selectSheetIn(o.geometry.value, state()));
  }

  /** ⌘A: inside a table its data, the table, then the sheet; else the current region around the active cell, then the whole sheet (Excel). */
  async function selectAll() {
    const at = seq;
    const a = active.value;
    // A big block would load every tile one by one: the host's region answers every read at once
    // (inside it filled, outside empty), so render-ts grows exactly to it.
    const host = o.region ? await o.region(a.row, a.col).catch(() => null) : null;
    if (at !== seq) return;
    const inHost = (row: number, col: number) => !!host && row >= host.firstRow && row <= host.lastRow && col >= host.firstCol && col <= host.lastCol;
    const filled = host ? inHost : (row: number, col: number) => o.filledNow?.(row, col) ?? hasValue(row, col);
    const next = await selectAllIn(o.geometry.value, state(), filled, o.tables?.());
    if (at === seq) apply(next);
  }

  /** Handles a navigation key; true when it did. Copy and Esc are the viewer's. */
  function handleKey(e: KeyboardEvent): boolean {
    // The layout's tables: Tab on a table's last cell adds a row.
    const a = selectionKeyAction(e, o.geometry.value, state(), () => o.pageRows(), o.tables?.());
    if (!a) return false;
    switch (a.kind) {
      case "move":
        move(a.dr, a.dc, a.extend, a.n);
        break;
      case "edge":
        void moveToEdge(a.dr, a.dc, a.extend);
        break;
      case "select":
        select(a.row, a.col, a.extend);
        break;
      case "selectRect":
        selectRect(a.rect);
        break;
      case "selectAll":
        void selectAll();
        break;
      case "addTableRow":
        if (!o.addTableRow?.(a.table, a.row, a.col)) move(0, 1, false, 1);
        break;
      case "selectAxis":
        // Ctrl+Space: the selection's columns, ⇧Space its rows; in a table its steps first.
        apply(selectAxisIn(o.geometry.value, state(), a.axis, o.tables?.()));
        break;
    }
    return true;
  }

  return { active, anchor, range, ranges, usedRange, usedRanges, extra, isRange, select, selectRect, selectFrom, addRect, toggleCell, selectSheet, selectAll, move, moveToEdge, dataEdge, handleKey };
}
