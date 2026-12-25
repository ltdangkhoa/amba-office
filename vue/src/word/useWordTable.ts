/**
 * Table edits and the page break in the Word page view: the format bar's table menu,
 * cell shading and page break button, the same table items in the page's right-click menu, and
 * ⌘Enter. A caret or selection in a table becomes the address `docx_table_edit` takes
 * (`tableTarget.ts`, from the layout's `tables`).
 *
 * Each action is one write (`useWordEditor.writeTable`) run in the typing queue
 * (`typing.exclusive`: what was typed is written first), then the pages are laid out again and
 * the caret goes to a sensible cell of the new layout (`caretCellAfter`). One undo step each:
 * undo restores the revision snapshot (`docx_revert_owner_edit`), redo runs the edit again.
 * Refusals (nested table, tracked row, a cut merge, an odd grid) are shown by the editor.
 *
 * New tables: the bar's "Table" picker inserts an empty rows x columns table at the caret, and
 * ⌘V of a spreadsheet range (HTML table or TSV, `wordPasteTable.ts`) inserts it as a table with
 * the cells' formatting. Both are one write (`docx_insert_table`) and one undo step, and
 * the caret lands in the first cell. Inside a table cell nothing is inserted (no nested tables):
 * the picker says so, and a paste there fills the table from that cell on (`docx_paste_table_cells`:
 * rows added at the bottom, extra columns left out and said so). A paste over a selection outside
 * tables replaces the selected text with the table (one write, one undo); a selection that touches
 * a table is pasted as plain text (`wordPasteRoute.ts`). A table in a header or footer is in the layout's `storyTables`
 * (`allTables`): a caret there gives a target with the part, so the row, column, merge and shading edits and a
 * paste into a cell run on that part (`docx_table_edit`, `docx_paste_table_cells` with the part as `target`), and
 * the caret returns to the cell after.
 */
import { computed, nextTick, shallowRef, watch, type Ref } from "vue";
import type { WordTextKey } from "./wordMessages";
import type { FormatControl } from "../format-bar";
import type { WordMenuItem } from "./port";
import type { DocxFragmentInfo, DocxPageLayout, DocxTableCell, DocxTableEdit, DocxNewTable, DocxPastedTable } from "./types";
import type { DocCaret } from "./caretNav";
import type { PageText } from "./pageText";
import { tellParagraph } from "./caretAim";
import { caretToOffset } from "./paraOffset";
import { adjacentCell, allTables, cellOfParagraph, firstParagraphOfTable, menuState, paragraphOfCell, tableTarget, type TableTarget } from "./tableTarget";
import type { useWordEditor } from "./useWordEditor";
import { paragraphTexts } from "./wordDoc";
import { cpLength } from "./typingModel";
import { caretOfOffset } from "./useWordEditView";
import { tableClip, writeTableClip } from "./wordTableCopy";
import { pastedTableOf } from "./wordPasteTable";
import { movedEdit } from "./wordTableSize";
import { routePaste, type PasteEnd } from "./wordPasteRoute";
import { caretCellAfter, MAX_NEW_COLS, MAX_NEW_ROWS, SIZE_ITEMS, TABLE_ITEMS, tableControls, tableEdit, tableItemEnabled, tableItemLabel } from "./wordFormatAdapter";

type Params = Record<string, string | number>;

/** How long the caret waits for the new layout after a write. */
const LAYOUT_WAIT_MS = 4000;
/** The right-click menu offers these (shading is in the bar; the colour needs its palette). */
const MENU_VALUES = new Set(TABLE_ITEMS.map(([v]) => v).filter((v) => !["border:outer", "border:bottom"].includes(v)));

export interface WordTableOptions {
  editor: ReturnType<typeof useWordEditor>;
  /** Runs a write once typing is written (`useWordTyping.exclusive`). */
  exclusive: (job: () => Promise<unknown>) => Promise<unknown>;
  /** The same for Tab (`typingMoves`; `job`: true when it moved the caret): a text that is not saved does not stop it. */
  tab: (job: () => Promise<boolean>, inCell: (paragraph: number) => boolean, back: boolean, first?: () => Promise<boolean | null>) => Promise<unknown>;
  /** Caret keys wait: only when they are done is it known whether the caret is in a cell. */
  walking: () => boolean;
  layout: Ref<DocxPageLayout | null>;
  textOf: (page: number) => PageText | null;
  fragmentsOf: (page: number) => DocxFragmentInfo[];
  /** The page selection in document order (null when collapsed). */
  range: () => [DocCaret, DocCaret] | null;
  /** The page caret as paragraph and offset. */
  caretPosition: () => { paragraph: number | null; offset: number | null } | null;
  /** Changes when the caret or the selection moves. */
  placeKey: () => unknown;
  /** Selects the text between two carets (just the caret when `to` is null): Tab into a cell. */
  select?: (from: DocCaret, to: DocCaret | null) => void;
  /** Gives the page its keyboard back after the picker's fields had it. */
  focusViewer?: () => void;
  t: (key: WordTextKey, params?: Params) => string;
}

export function useWordTable(o: WordTableOptions) {
  const ed = o.editor;

  const paragraphOf = (c: DocCaret) => caretToOffset(o.textOf(c.page), c, o.fragmentsOf(c.page))?.paragraph ?? null;

  /** The table target of the selection, or of the caret (null outside tables). */
  function currentTarget(): TableTarget | null {
    const tables = allTables(o.layout.value);
    if (!tables?.length) return null;
    const r = o.range();
    if (r) {
      const [a, b] = r.map(paragraphOf);
      return a === null || b === null ? null : tableTarget(tables, a, b);
    }
    const p = o.caretPosition()?.paragraph;
    return p === null || p === undefined ? null : tableTarget(tables, p);
  }

  const state = computed(() => {
    o.placeKey();
    return menuState(o.layout.value ? currentTarget() : null);
  });
  const caretOutside = computed(() => {
    o.placeKey();
    const p = o.caretPosition()?.paragraph;
    return p !== null && p !== undefined && !cellOfParagraph(allTables(o.layout.value), p);
  });

  /** The bar's table controls: enabled in a table, the page break outside one. */
  const controls = computed<FormatControl[]>(() => tableControls(state.value, o.t, ed.editable.value && !ed.readOnly.value && caretOutside.value, ed.editable.value && !ed.readOnly.value));

  /** Waits until the layout of `version` is shown (false after a timeout). */
  function layoutAt(version: string): Promise<boolean> {
    if (o.layout.value?.fileVersion === version) return Promise.resolve(true);
    return new Promise((resolve) => {
      const timer = setTimeout(() => {
        stop();
        resolve(false);
      }, LAYOUT_WAIT_MS);
      const stop = watch(o.layout, (l) => {
        if (l?.fileVersion !== version) return;
        clearTimeout(timer);
        stop();
        resolve(true);
      });
    });
  }

  /** The command target of a table in a header or footer (none for a body table). */
  const partTarget = (t: { part?: string }) => (t.part ? ({ kind: "part", part: t.part } as const) : undefined);

  /** Whether the file takes table edits now (said when it is busy). */
  function writable(): boolean {
    if (ed.editable.value && ed.readOnly.value) ed.notify("canvas_edit_busy_notice", true);
    return ed.editable.value && !ed.readOnly.value;
  }

  /** Writes the edit `pick` names (`pick` runs once typing is written); false when it names none. */
  async function write(pick: () => [TableTarget, DocxTableEdit] | null): Promise<boolean> {
    if (!writable()) return false;
    let ok = false;
    // The caret is placed inside the queued job: keys typed meanwhile wait for the new layout.
    await o.exclusive(async () => {
      const picked = pick();
      if (picked) ok = await writeEdit(...picked);
    });
    return ok;
  }

  /** `write` from inside the typing queue; `firstColumn`: the caret goes to the new row's first cell. */
  async function writeEdit(tg: TableTarget, edit: DocxTableEdit, firstColumn = false): Promise<boolean> {
    const where = partTarget(tg);
    // A deleted table's first paragraph index is the one of the paragraph after it.
    const afterTable = edit.kind === "deleteTable" && !tg.part ? firstParagraphOfTable(allTables(o.layout.value), tg.table) : null;
    const res = await ed.writeTable(edit, where);
    if (!res) return false;
    if (res.revisionId) ed.push({ kind: "table", edit, ...(where ? { target: where } : {}), revisionId: res.revisionId });
    const cell = caretCellAfter(edit, tg, res);
    // Tab in a table's last cell: the caret goes to the new row's first cell.
    if (cell && firstColumn) cell[1] = 0;
    if ((cell || afterTable !== null) && (await layoutAt(res.fileVersion))) {
      const l = o.layout.value;
      const paragraph = afterTable !== null ? Math.min(afterTable, Math.max(0, (l?.paragraphCount ?? 1) - 1)) : cell && paragraphOfCell(allTables(l), tg.table, cell[0], cell[1], tg.part);
      if (paragraph !== null && paragraph !== undefined) {
        ed.aims.put({ paragraph, offset: 0, version: res.fileVersion });
        await nextTick();
      }
    }
    return true;
  }

  /** The pages a target was picked in. */
  const pickedIn = new WeakMap<TableTarget, DocxPageLayout>();
  function picked<T extends TableTarget | null>(tg: T): T {
    if (tg && o.layout.value && !pickedIn.has(tg)) pickedIn.set(tg, o.layout.value);
    return tg;
  }

  /** The cells `tg` was picked for in the pages shown now; null (said) when they are not told. */
  function followed(tg: TableTarget): TableTarget | null {
    const l = o.layout.value;
    const was = pickedIn.get(tg) ?? l;
    if (l === was) return tg;
    const { row, col, rows, cols } = tg.rect;
    const [a, b] = [[row, col], [row + rows - 1, col + cols - 1]].map(([r, c]) => {
      const p = paragraphOfCell(allTables(was), tg.table, r, c, tg.part);
      return p === null ? null : tellParagraph(ed, was, p, l);
    });
    const now = a === null || b === null ? null : tableTarget(allTables(l), a, b);
    if (!now) ed.notify("word_edit_refused_caret", true);
    // One merged cell stays the row and the column it was picked in.
    return now && { ...now, rowRange: { row: now.rect.row + tg.rowRange.row - row, rows: tg.rowRange.rows }, colRange: { col: now.rect.col + tg.colRange.col - col, cols: tg.colRange.cols } };
  }

  /** Writes the edit for control `id` / `value` on `target` (default: the caret or selection). */
  function act(id: string, value: string, target?: TableTarget | null): Promise<boolean> {
    if (target) picked(target);
    const was = (target && pickedIn.get(target)) ?? o.layout.value;
    return write(() => {
      const tg = target ? followed(target) : currentTarget();
      const edit = tg && tableEdit(id, value, tg);
      // Nothing goes that someone else wrote and the user has not seen.
      if (edit?.kind.startsWith("delete") && !ed.onlyOwn(was, o.layout.value)) return ed.notify("canvas_edit_conflict", true), null;
      return tg && edit ? [tg, edit] : null;
    });
  }

  /** The size dialog ("Column width", "Row height"): what it is for and the cells it was opened on. */
  const sizeDialog = shallowRef<{ kind: "col" | "row"; target: TableTarget } | null>(null);
  function openSize(kind: "col" | "row", target?: TableTarget | null) {
    const tg = target ?? currentTarget();
    if (!tg || !ed.editable.value) return;
    if (ed.readOnly.value) return ed.notify("canvas_edit_busy_notice", true);
    picked(tg);
    sizeDialog.value = { kind, target: tg };
  }
  const closeSize = () => {
    sizeDialog.value = null;
    o.focusViewer?.();
  };
  /** Writes the dialog's edit (one undo step) and closes it. */
  async function applySize(edit: DocxTableEdit): Promise<boolean> {
    const tg = sizeDialog.value?.target;
    if (!tg) return false;
    const ok = await write(() => {
      const now = followed(tg);
      return now && [now, movedEdit(edit, tg, now)];
    });
    closeSize();
    return ok;
  }

  /** A control of the bar was picked: a table entry, a shading colour or the page break. */
  function run(id: string, value?: string): Promise<boolean> {
    if (id === "pageBreak") return pageBreak();
    if (id === "insertTable") {
      const [r, c] = (value ?? "").split("x").map(Number);
      if (!(r >= 1 && r <= MAX_NEW_ROWS && c >= 1 && c <= MAX_NEW_COLS)) return Promise.resolve(false);
      return insertTable({ rows: r, cols: c });
    }
    if (id === "table" && SIZE_ITEMS.has(value ?? "")) {
      openSize(value === "colWidth" ? "col" : "row");
      return Promise.resolve(true);
    }
    return act(id, value ?? "");
  }

  const textOfParagraph = (p: number) => (o.layout.value ? (paragraphTexts(o.layout.value).get(p)?.text ?? "") : "");

  /** Inserts a table at the caret: empty (`rows` x `cols`) or the pasted cells; not inside a table cell.
   * With `over` the selected text is removed first, in the same write. */
  async function insertTable(table: DocxNewTable, over = false): Promise<boolean> {
    if (!ed.editable.value) return false;
    if (ed.readOnly.value) {
      ed.notify("canvas_edit_busy_notice", true);
      return false;
    }
    let ok = false;
    await o.exclusive(async () => {
      const sel = over ? selectionEnds() : null;
      const pos = over ? sel?.[0] : o.caretPosition();
      const l = o.layout.value;
      if (!l || !pos || pos.paragraph === null || pos.offset === null) {
        ed.notify("wtbl_new_need_caret", true);
        return;
      }
      if (cellOfParagraph(allTables(l), pos.paragraph)) {
        ed.notify("wtbl_new_in_table", true);
        return;
      }
      const expected = textOfParagraph(pos.paragraph);
      const to = sel ? { paragraph: sel[1].paragraph, offset: sel[1].offset, expected: textOfParagraph(sel[1].paragraph) } : undefined;
      const res = await ed.writeNewTable(pos.paragraph, expected, pos.offset, table, to);
      if (!res) return;
      ok = true;
      if (res.revisionId) ed.push({ kind: "newTable", paragraph: pos.paragraph, expected, offset: pos.offset, table, ...(to ? { to } : {}), revisionId: res.revisionId });
    });
    if (ok) o.focusViewer?.();
    return ok;
  }

  /** Pastes `pasted` into the cells of `table` from cell (`row`, `col`): rows are added at the bottom, columns
   * that do not fit are left out (and said so). One write, one undo step; the caret goes back to the cell. */
  async function fillTable(pasted: DocxPastedTable, at: { table: number; row: number; col: number; part?: string }): Promise<boolean> {
    if (!ed.editable.value) return false;
    if (ed.readOnly.value) {
      ed.notify("canvas_edit_busy_notice", true);
      return false;
    }
    let version: string | null = null;
    const aim = ed.aims.now();
    const was = o.layout.value;
    await o.exclusive(async () => {
      // Nothing in the cells is written over that someone else wrote and the user has not seen.
      if (!ed.onlyOwn(was, o.layout.value)) return ed.notify("canvas_edit_conflict", true);
      // The caret's cell may have another number by now.
      const now = routePaste(allTables(o.layout.value), o.caretPosition()?.paragraph ?? null, null);
      if (now.kind !== "fill") return ed.notify("word_edit_refused_caret", true);
      at = now;
      const where = partTarget(at);
      const res = await ed.writeFillTable(at.table, at.row, at.col, pasted, where);
      if (!res) return;
      version = res.fileVersion;
      if (res.revisionId) ed.push({ kind: "fillTable", table: at.table, row: at.row, col: at.col, pasted, ...(where ? { target: where } : {}), revisionId: res.revisionId });
      if (res.clippedCols > 0) ed.notify("wtbl_paste_clipped_cols", true, { count: String(res.clippedCols) });
      else if (res.clippedRows > 0) ed.notify("wtbl_paste_clipped_rows", true, { count: String(res.clippedRows) });
    });
    const v = version as string | null;
    if (!v) return false;
    if (await layoutAt(v)) {
      const paragraph = paragraphOfCell(allTables(o.layout.value), at.table, at.row, at.col, at.part);
      if (paragraph !== null) ed.aims.put({ paragraph, offset: 0, version: v }, aim);
    }
    o.focusViewer?.();
    return true;
  }

  /** The page selection as paragraph offsets in document order, null when collapsed. */
  function selectionEnds(): [PasteEnd, PasteEnd] | null {
    const r = o.range();
    if (!r) return null;
    const [a, b] = r.map((c) => caretToOffset(o.textOf(c.page), c, o.fragmentsOf(c.page)));
    return a && b ? [a, b] : null;
  }

  /** ⌘V with a spreadsheet range on the clipboard (true when it took the paste): a caret in a table cell fills
   * the table from there, a selection outside tables is replaced by the new table, else a table goes in at the
   * caret. A selection that touches a table is left to the text paste (`routePaste`). */
  function handlePaste(e: ClipboardEvent): boolean {
    if (!ed.editable.value) return false;
    const d = e.clipboardData;
    const html = d?.getData("text/html");
    const text = d?.getData("text/plain");
    if (!html && !text) return false;
    const res = pastedTableOf(html, text);
    if (!res) return false;
    const sel = o.range() ? selectionEnds() : null;
    if (o.range() && !sel) return false;
    const route = routePaste(allTables(o.layout.value), o.caretPosition()?.paragraph ?? null, sel);
    if (route.kind === "text") return false;
    e.preventDefault();
    if ("tooBig" in res) ed.notify("wtbl_paste_too_big", true);
    else if (route.kind === "fill") void fillTable(res.table, route);
    else if (route.kind === "replace") void insertTable({ pasted: res.table }, true);
    else void insertTable({ pasted: res.table });
    return true;
  }

  /** A page break at the caret (⌘Enter); not inside a table. */
  async function pageBreak(): Promise<boolean> {
    if (!ed.editable.value) return false;
    if (ed.readOnly.value) {
      ed.notify("canvas_edit_busy_notice", true);
      return false;
    }
    let ok = false;
    await o.exclusive(async () => {
      const pos = o.caretPosition();
      const l = o.layout.value;
      if (!l || !pos || pos.paragraph === null || pos.offset === null) return;
      if (cellOfParagraph(allTables(l), pos.paragraph)) {
        ed.notify("wtbl_break_in_table", true);
        return;
      }
      const expected = paragraphTexts(l).get(pos.paragraph)?.text ?? "";
      const res = await ed.writePageBreak(pos.paragraph, expected, pos.offset);
      if (!res) return;
      ok = true;
      if (res.revisionId) ed.push({ kind: "pageBreak", paragraph: pos.paragraph, expected, offset: pos.offset, revisionId: res.revisionId });
    });
    return ok;
  }

  /** Puts the selection on the text of `cell` (Word selects a cell's content when Tab enters it);
   * a page not decoded yet is asked for through the pending caret. Not `whole`: only the caret goes there, the
   * cell may say what the user has not seen. */
  function enterCell(cell: DocxTableCell, whole: boolean) {
    const l = o.layout.value;
    if (!l) return;
    const len = cpLength(paragraphTexts(l).get(cell.last)?.text ?? "");
    const a = caretOfOffset(l, cell.first, 0, o.textOf, o.fragmentsOf);
    const b = cell.first === cell.last && len === 0 ? a : caretOfOffset(l, cell.last, len, o.textOf, o.fragmentsOf);
    if (!whole) ed.aims.put({ paragraph: cell.first, offset: 0, version: l.fileVersion });
    else if (!ed.aims.current()) ed.aims.put({ paragraph: cell.last, offset: len, anchor: { paragraph: cell.first, offset: 0 }, version: l.fileVersion });
    else if (o.select && a && a !== "missing" && b && b !== "missing") o.select(a, b === a ? null : b);
    else ed.pendingCaret.value = { paragraph: cell.first, offset: 0, version: l.fileVersion };
  }

  /** Tab / Shift+Tab in a table cell: the next / previous cell with its text selected; Tab in the
   * last cell adds a row (one undo step) and goes to its first cell. `first`: see `typingMoves`. */
  async function tabCell(back: boolean, first?: () => Promise<boolean | null>) {
    const from = o.caretPosition()?.paragraph ?? null;
    // A new row cannot wait for the other writer's run: refused at once, before the keys behind it.
    if (ed.fileBusy.busy.value && !o.walking() && from !== null && adjacentCell(allTables(o.layout.value), from, back ? -1 : 1) === "end") return void writable();
    // One queued job, on the pages with all that was typed: an Enter in the cell gave the cells behind it other
    // paragraph numbers. Keys typed after the Tab wait for the cell, or for the new row and its caret.
    const was = o.layout.value;
    await o.tab(async () => {
      const p = o.caretPosition()?.paragraph ?? null;
      if (p === null) return ed.notify("word_edit_refused_caret", true), false;
      const tables = allTables(o.layout.value);
      const next = adjacentCell(tables, p, back ? -1 : 1);
      if (next && typeof next !== "string") return enterCell(next, ed.onlyOwn(was, o.layout.value)), true;
      if (next !== "end") return true;
      // A new row is a write.
      if (ed.held.value?.view.value) return ed.notify("word_held_first", true), false;
      const tg = writable() ? tableTarget(tables, p) : null;
      const edit = tg && tableEdit("table", "rowBelow", tg);
      if (tg && edit) await writeEdit(tg, edit, true);
      return false;
    }, isCell, back, first);
  }

  /** ⌘C with cells of one table selected: tab-separated text and an HTML table on the clipboard
   * (false when the selection is not across cells, or the clipboard refused). */
  async function copyCells(): Promise<boolean> {
    const l = o.layout.value;
    const r = o.range();
    if (!l || !r) return false;
    const [a, b] = r.map(paragraphOf);
    if (a === null || b === null) return false;
    const clip = tableClip({ tables: allTables(l), layout: l, ends: [a, b], textOf: o.textOf, fragmentsOf: o.fragmentsOf });
    return !!clip && (await writeTableClip(clip));
  }

  const isCell = (paragraph: number) => !!cellOfParagraph(allTables(o.layout.value), paragraph);
  /** Whether the caret is in a table cell. */
  function inCell(): boolean {
    const p = o.caretPosition()?.paragraph;
    return p !== null && p !== undefined && isCell(p);
  }

  /** Tab in a table and ⌘Enter (a page break); true when handled. */
  function handleKey(e: KeyboardEvent): boolean {
    if (ed.editable.value && !e.isComposing && e.key === "Tab" && !e.metaKey && !e.ctrlKey && !e.altKey && (o.walking() || inCell())) {
      e.preventDefault();
      void tabCell(e.shiftKey);
      return true;
    }
    if (!ed.editable.value || e.isComposing || e.key !== "Enter" || !(e.metaKey || e.ctrlKey) || e.shiftKey || e.altKey) return false;
    e.preventDefault();
    void pageBreak();
    return true;
  }

  /** The table target of a right-click at (`x`, `y`) of `page`: the selection when the click is
   * inside it, else the cell under the pointer. */
  function targetAt(page: number, x: number, y: number): TableTarget | null {
    const tables = allTables(o.layout.value);
    if (!tables?.length) return null;
    const inside = (r: { x: number; y: number; w: number; h: number } | undefined) => !!r && x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h;
    const frag = o.fragmentsOf(page).find((f) => inside(f.cell ?? f.rect));
    if (!frag) return null;
    const here = tableTarget(tables, frag.paragraph);
    const sel = currentTarget();
    if (here && sel && sel.table === here.table && here.rect.row >= sel.rect.row && here.rect.col >= sel.rect.col && here.rect.row + here.rect.rows <= sel.rect.row + sel.rect.rows && here.rect.col + here.rect.cols <= sel.rect.col + sel.rect.cols) return sel;
    return here;
  }

  /** The table items of the right-click menu at a point (empty outside tables). */
  function menuItems(page: number, x: number, y: number): WordMenuItem[] {
    const target = picked(targetAt(page, x, y));
    if (!target || !ed.editable.value) return [];
    const st = menuState(target);
    return TABLE_ITEMS.filter(([value]) => MENU_VALUES.has(value)).map(([value, icon, key]) => ({
      id: `wtbl-${value}`,
      label: tableItemLabel(value, key, st, o.t),
      icon,
      disabled: ed.readOnly.value || !tableItemEnabled(value, st),
      run: () => (SIZE_ITEMS.has(value) ? openSize(value === "colWidth" ? "col" : "row", target) : void act("table", value, target)),
    }));
  }

  return { state, controls, copyCells, run, act, write, sizeDialog, openSize, closeSize, applySize, pageBreak, insertTable, fillTable, handlePaste, handleKey, tabCell, menuItems, currentTarget };
}
