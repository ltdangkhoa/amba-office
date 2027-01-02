/**
 * The tools of the sheet editor: list validation, spilled results, the frame of a cut, the
 * entries of the cell menu beside the grid's own, the format bar, clearing cells, notes and links, rows,
 * columns and cells with their sizes, sorting and filtering, find and replace, tables, pictures and
 * charts, pivot tables, the number check, frozen panes, the PDF and cleaning. Made after the shell, for its `attach`.
 */
import { createEditOps, type SheetTab } from "amba-office-render";
import { sheetQuestions, sheetTableItems, useSheetCellActions, useSheetCondFormat, useSheetDataValidation, useSheetFilter, useSheetFreeze, useSheetHideLines, useSheetNames, useSheetNumberCheck, useSheetNumberText, useSheetReplace, useSheetResize, useSheetSort, useSheetSortFilter, useSheetSpill, useSheetStructure, useSheetTableDesign, useSheetValidation, type SheetFrozenView, type SheetMenuItem, type SheetShell, type SheetTextKey, type SheetTools } from "../sheet";
import { computed, getCurrentInstance } from "vue";
import { useFileTools } from "./fileTools";
import { useFormatBar } from "./formatBar";
import { useObjectTools } from "./objectTools";
import type { Office } from "./office";
import { usePivotTools } from "./pivotTools";
import { sheetWords } from "./sheetWords";

/** Notices that warn, and stay longer. */
const WARNINGS: SheetTextKey[] = ["canvas_edit_busy_notice", "canvas_edit_conflict", "canvas_edit_failed"];

/** Cells one "Replace all" writes at most: `MAX_REPLACE_CELLS` of the session crate. */
const MAX_REPLACE_CELLS = 1_000_000;

/** `frozenView`: what the shell was made with. */
export function useCellTools(office: Office, shell: SheetShell<SheetTab>, frozenView: SheetFrozenView) {
  const { locale } = office;
  const sheetT = sheetWords(office);
  const { editor, grid, paste, sel } = shell;
  const { edit } = shell.host;
  const sheet = () => shell.currentSheet.value?.name;

  // ─── List validation and spilled results ───
  const validation = useSheetValidation(shell);
  const spill = useSheetSpill(shell);

  // ─── Cut ───
  /** The frame of the cells that a paste will move, on their own sheet. */
  const cutBoxes = computed(() => {
    const mark = paste.cutMark.value;
    const geometry = grid.geometry.value;
    return mark && geometry && mark.sheet === sheet() ? geometry.boxes(mark.rect, grid.view.value) : [];
  });

  const notify = (key: SheetTextKey, params?: Record<string, string | number>, warn?: boolean) =>
    warn || WARNINGS.includes(key) ? shell.showNotice(sheetT(key, params), "warn", 4000) : shell.showNotice(sheetT(key, params));

  // ─── Rows, columns and cells ───
  const structure = useSheetStructure({
    editor,
    edit: { changeStructure: edit.changeStructure!, shiftCells: edit.shiftCells, revertOwnerEdit: edit.revertOwnerEdit },
    geometry: grid.geometry,
    sheetName: sheet,
    selection: () => sel.range.value,
    text: sheetT,
    notify,
  });

  const hideLines = useSheetHideLines({ editor, edit, geometry: grid.geometry, sheetName: sheet, selection: () => sel.range.value, text: sheetT, notify });

  const numberText = useSheetNumberText({ editor, edit, sheetName: sheet, canIgnore: () => ["xlsx", "xlsm"].includes(office.file.format), ranges: () => sel.usedRanges.value, cellAt: grid.cellAt, text: sheetT, notify });

  const condFormat = useSheetCondFormat({ editor, edit, sheetName: sheet, file: shell.host.file, selections: () => sel.ranges.value, notify });
  const dataValidation = useSheetDataValidation({ editor, edit, sheetName: sheet, file: shell.host.file, active: () => sel.active.value, selections: () => sel.ranges.value, notify });

  // ─── Sort and filter ───
  const place = {
    // Neither waits for typed texts that are still to be written, so it says why nothing happens.
    editor: { ...editor, readOnly: computed(() => editor.readOnly.value || editor.commits.value > 0) },
    edit,
    file: shell.host.file,
    sheetName: sheet,
    locale: () => locale.value,
    selection: () => sel.usedRange.value,
    active: () => sel.active.value,
    text: sheetT,
    notify,
  };
  const sort = useSheetSort(place);
  const filter = useSheetFilter({
    ...place,
    sort,
    fileVersion: () => grid.layout.value?.fileVersion,
    geometry: grid.geometry,
    view: grid.view,
    tables: () => grid.layout.value?.tables,
  });
  const sortFilter = useSheetSortFilter({ sort, filter, text: sheetT });

  // ─── Find and replace ───
  const replace = useSheetReplace({ ...place, find: () => shell.find, cap: MAX_REPLACE_CELLS });

  // ─── Tables ───
  const ask = office.questions() ?? sheetQuestions(getCurrentInstance()?.appContext);
  // At its full extent: a table is not made over a whole sheet.
  const selection = () => sel.range.value;
  const tableDesign = useSheetTableDesign({ ...place, selection, design: () => editor.tables.design, ask });
  /** A typed text that is still to be written may be in the table: says so, as for the other writes. */
  const afterCommits = ({ run, children, ...item }: SheetMenuItem): SheetMenuItem => ({
    ...item,
    ...(children ? { children: children.map(afterCommits) } : {}),
    run: () => (editor.commits.value > 0 ? notify("canvas_edit_busy_notice") : run()),
  });
  const tableItems = () => [...sheetTableItems({ tables: editor.tables, selection: selection(), ask, text: sheetT }), ...tableDesign.menuItems()].map(afterCommits);

  // ─── Pictures, shapes and charts ───
  const { drawings, drawing, links, openUrl, tools: objects } = useObjectTools(office, shell, { ...place, ask });

  // ─── Clear contents, notes and links ───
  const fileVersion = () => grid.layout.value?.fileVersion;
  const cells = useSheetCellActions({
    ...place,
    selections: () => sel.usedRanges.value,
    fileVersion,
    geometry: grid.geometry,
    view: grid.view,
    jump: links.jumpTo,
    openUrl,
  });

  // ─── Defined names ───
  const names = useSheetNames({
    editor,
    edit,
    file: shell.host.file,
    viewing: shell.viewing,
    sheetName: sheet,
    sheets: () => shell.tabs.names.value,
    fileVersion,
    selections: () => sel.ranges.value,
    jump: (name, cells) => links.jumpTo(name, cells.firstRow, cells.firstCol, cells),
    notify,
  });

  // ─── Pivot tables ───
  const pivots = usePivotTools(shell, { ...place, fileVersion });

  // ─── PDF and cleaning ───
  const whole = useFileTools(office, shell, { ...place, editor, selection: () => sel.usedRange.value });

  // ─── Number check ───
  const numberCheck = useSheetNumberCheck({
    ...place,
    fileVersion,
    sheetNames: () => shell.tabs.tabs.value.map((s) => s.name),
    activeSheetIndex: shell.activeSheetIndex,
    geometry: grid.geometry,
    view: grid.view,
    ready: shell.ready,
    select: sel.select,
    reveal: shell.reveal,
  });

  // ─── Formats ───
  const bar = useFormatBar(office, shell, [drawings.chart, sortFilter], notify);

  // ─── Widths and heights ───
  const resize = useSheetResize({
    edit,
    geometry: grid.geometry,
    view: grid.view,
    scroller: shell.scroller,
    sheetName: sheet,
    selection: () => sel.range.value,
    showFormulas: () => shell.showFormulas.value,
    canResize: () => editor.editable.value && !editor.readOnly.value,
    saving: () => editor.saving.value,
    zoom: () => grid.zoom.value,
    grid,
    editor,
    locale: place.locale,
    label: (axis, size, px) => sheetT(axis === "col" ? "canvas_resize_width" : "canvas_resize_height", { size, px }),
  });

  // ─── Frozen panes ───
  const freeze = useSheetFreeze({
    view: frozenView,
    editor,
    edit,
    sheetName: sheet,
    active: () => sel.active.value,
    fileFrozen: () => grid.layout.value?.frozen ?? null,
    text: sheetT,
    notify,
  });
  /** Also of a file that is not edited: its panes are frozen until it closes. */
  const freezeItems = (): SheetMenuItem[] =>
    freeze.menuItems().map((item) => ({ ...item, run: () => (editor.saving.value || editor.commits.value > 0 ? notify("canvas_edit_busy_notice") : item.run()) }));

  // ─── Menu and keys ───
  const ops = createEditOps({
    paste,
    structure,
    format: { handleKey: bar.format.handleKey, run: bar.run, apply: bar.format.apply, current: () => bar.format.format.value },
    editable: () => editor.editable.value,
    readOnly: () => editor.readOnly.value,
  });
  function menuItems(): SheetMenuItem[] {
    if (!editor.editable.value) return [...freezeItems(), ...whole.menuItems()];
    const items = ops.menu([...structure.menuItems(), ...hideLines.menuItems()]).map((item) => {
      if (!("labelKey" in item)) return item;
      const { labelKey, ...rest } = item;
      return { ...rest, label: sheetT(labelKey) };
    });
    return [...items, ...numberText.menuItems(), ...cells.menuItems(), ...tableItems(), ...sortFilter.menuItems(), ...freezeItems(), ...pivots.menuItems(), ...whole.menuItems()];
  }

  const tools: SheetTools = {
    keys: { hideLines, validation, sortFilter, drawings, spill, cellActions: cells, editOps: { ...ops, handleKey: (e) => tableDesign.handleKey(e) || ops.handleKey(e) } },
    replace,
    names,
    validate: validation.allows,
    replayResize: resize.replay,
    spilledFormula: () => spill.spilledFormula.value,
    drawing: objects.drawing,
    pointer: { ...objects.pointer, beforeDown: () => (validation.close(), filter.close()), hasLink: (row, col) => !!cells.linkAt(row, col) },
    hover: cells.setHover,
    click: cells.onClick,
    objectMenu: objects.objectMenu,
    menuItems,
  };
  return { tools, validation, spill, cutBoxes, structure, hideLines, numberText, condFormat, dataValidation, names, cells, sort, filter, replace, tableDesign, numberCheck, bar, resize, freeze, drawings, drawing, pivots, pdf: whole.pdf, tidy: whole.tidy };
}
