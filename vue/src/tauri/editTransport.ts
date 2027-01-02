/**
 * The writes of one open file, as `amba-office-render`'s edit history calls them. A refused or
 * failed write rejects with `{ kind, message, … }`; the file is then unchanged.
 */
import { cutRefusalKey, isBinarySaveRefusal, isFilteredRowsRefusal, shiftRefusalKey, sortFilterRefusalKey, type OfficeLocale, type SheetRange } from "amba-office-render";
import { badLinkReason, type SheetEditTransport, type SheetTableCall } from "../sheet";
import { commands, type ObjectChange, type Reader, type TableChange } from "./commands";
import type { Office } from "./office";
import { isTextFile } from "./textFormat";
import { isOfficeError } from "./words";

/** The editor reads these reasons itself, and words them. */
const knownToEditor = (reason: string) =>
  isBinarySaveRefusal(reason) || !!cutRefusalKey(reason) || !!shiftRefusalKey(reason) || !!sortFilterRefusalKey(reason) || isFilteredRowsRefusal(reason) || /\bpackage_too_large\b/.test(reason);

/** The same error with its reason in the person's language. `known`: a reason the caller reads itself. */
type Worded = <T>(call: Promise<T>, known?: (reason: string) => boolean) => Promise<T>;
const wordedBy =
  ({ errorText }: Pick<Office, "errorText">): Worded =>
  (call, known = knownToEditor) =>
    call.catch((e: unknown) => {
      if (!isOfficeError(e)) throw { kind: "failed", message: errorText(e) };
      throw known(e.message) ? e : { ...e, message: errorText(e) };
    });

/** A refused pivot. The editor finds its text by the code and values that come with it. */
const pivotRefused = (reason: string) => /\bpivot_\w+_refused\[/.test(reason);

/** The four numbers of a range, without what else a selection holds. */
const plain = ({ firstRow, firstCol, lastRow, lastCol }: SheetRange) => ({ firstRow, firstCol, lastRow, lastCol });

/** A reader in the language `locale`, on the day this computer shows. */
function reader(locale: OfficeLocale): Reader {
  const now = new Date();
  return { locale, today: { year: now.getFullYear(), month: now.getMonth() + 1, day: now.getDate() } };
}

export function editTransport(office: Pick<Office, "file" | "locale" | "t" | "errorText" | "signature">): SheetEditTransport {
  const { file, t, signature } = office;
  const { id, format, leftOut } = file;
  const worded = wordedBy(office);
  /** Typed dates and numbers are read in this language. */
  const usual = () => office.locale.value;

  const changeObject = (sheet: string, anchor: number, change: ObjectChange, base: string) =>
    // The link box shows why an address is not taken.
    worded(commands.changeObject(id, sheet, anchor, change, base), (reason) => knownToEditor(reason) || badLinkReason(reason) !== null);

  const edit: SheetEditTransport = {
    writeCells: (sheet, cells, base) => worded(commands.editCells(id, sheet, cells, base, usual())),
    async revertOwnerEdit(revision, base) {
      const done = await worded(commands.undo(id, revision, base));
      return { fileVersion: done.fileVersion, revisionId: done.revisionId ?? "" };
    },
    paste(sheet, cells, merges, valuesOnly, base, cut) {
      if (!cells.length) return Promise.reject({ kind: "invalid", message: t("paste_empty") });
      return worded(commands.paste(id, sheet, { cells, merges, valuesOnly, cut }, base, usual()));
    },
    fill: (sheet, source, target, toggle, base) => worded(commands.fill(id, sheet, { source: plain(source), target: plain(target), toggle }, base)),
    previewFill: (sheet, source, target, toggle) => worded(commands.fillPreview(id, sheet, { source: plain(source), target: plain(target), toggle }, usual())),
    putCells: (sheet, cells, base) => worded(commands.putCells(id, sheet, cells, base)),
    changeStructure: (sheet, axis, action, at, count, base) => worded(commands.changeLines(id, sheet, { axis, action, at, count }, base)),
    hideLines: (sheet, axis, at, count, hidden, base) => worded(commands.hideLines(id, sheet, { axis, at, count, hidden }, base)),
    numberText: (sheet, areas, to, base) => worded(commands.numberText(id, sheet, areas.map(plain), to, base, usual())),
    clearContents: (sheet, areas, base) => worded(commands.clear(id, sheet, areas.map(plain), base)),
    format(sheet, areas, action, base) {
      const plainAction = action.kind === "copyFormat" ? { ...action, from: plain(action.from) } : action;
      return worded(commands.format(id, sheet, areas.map(plain), plainAction, base));
    },
    resize: (sheet, cols, rows, base) => worded(commands.resize(id, sheet, { cols, rows }, base)),
    resizeDefault: (sheet, size, base) => worded(commands.defaultSize(id, sheet, size, base)),
    calculate: (base) => worded(commands.calculate(id, base)),
    freeze: (sheet, rows, cols, base) => worded(commands.freeze(id, sheet, rows, cols, base)),
    readCellFormat: (sheet, row, col, locale) => worded(commands.cellFormat(id, sheet, { row, col }, locale ?? usual())),
    previewNumberFormat: (sheet, row, col, code, locale) => worded(commands.numberPreview(id, sheet, { row, col }, code, locale ?? usual())),
    readSelectionStats: (sheet, areas, locale) => worded(commands.stats(id, sheet, areas.map(plain), locale)),
    readSpills: (sheet) => worded(commands.spills(id, sheet)),
    readValidationList: (sheet, row, col, locale) => worded(commands.validationList(id, sheet, { row, col }, locale ?? usual())),
    listAccepts: (sheet, row, col, value, locale) => worded(commands.validationAccepts(id, sheet, { row, col }, value, locale ?? usual())),
    moveDrawing: (sheet, anchor, to, base) => changeObject(sheet, anchor, { kind: "move", to }, base),
    deleteDrawing: (sheet, anchor, base) => changeObject(sheet, anchor, { kind: "delete" }, base),
    setDrawingLink: (sheet, anchor, link, base) => changeObject(sheet, anchor, { kind: "link", link }, base),
    editChart: (sheet, anchor, change, base) => worded(commands.editChart(id, sheet, anchor, change, base)),
    readNotes: (sheet) => worded(commands.notes(id, sheet)),
    editNote: (sheet, row, col, change, base) => worded(commands.editNote(id, sheet, { row, col }, change, signature(), base)),
    sheetTabs: () => worded(commands.tabs(id)),
    changeSheets: (ops, base) => worded(commands.changeSheets(id, ops, base)),
    previewSheetDelete: (sheet) => worded(commands.sheetDeletePreview(id, sheet)),
  };
  if (isTextFile(file)) return textCalls(edit, { id, worded, usual });
  // Cells cannot be moved in the binary formats: the dialog then offers whole rows and columns only.
  if (format !== "xls" && format !== "xlsb") edit.shiftCells = (sheet, range, shift, base) => worded(commands.shiftCells(id, sheet, plain(range), shift, base));
  if (format === "xlsx" || format === "xlsm") {
    edit.planSort = (sheet, selection, row, col, locale) => worded(commands.sortPlan(id, sheet, plain(selection), { row, col }, locale ?? usual()));
    edit.sort = (sheet, range, keyCol, descending, header, base) => worded(commands.sort(id, sheet, { range: plain(range), keyCol, descending, header }, base));
    edit.sortLevels = (sheet, range, [first, ...then], header, base) => worded(commands.sort(id, sheet, { range: plain(range), keyCol: first.col, descending: first.descending, color: first.color, then, header }, base));
    edit.readSortColors = (sheet, range, header, col) => worded(commands.sortColors(id, sheet, plain(range), header, col));
    edit.readCellRule = (sheet, row, col, locale) => worded(commands.cellRule(id, sheet, { row, col }, locale ?? usual()));
    edit.cellAllows = (sheet, row, col, value, locale) => worded(commands.cellAllows(id, sheet, { row, col }, value, locale ?? usual()));
    edit.setValidation = (sheet, range, rule, base) => worded(commands.setValidation(id, sheet, range, rule, base, usual()));
    edit.addChart = (sheet, chart, base) => worded(commands.addChart(id, sheet, chart, base));
    edit.readNames = (locale) => worded(commands.names(id, locale ?? usual()));
    edit.editName = (change, base) => worded(commands.editName(id, change, base, usual()));
    edit.condFormats = (sheet) => worded(commands.condFormats(id, sheet, usual()));
    edit.editCondFormats = (sheet, change, base) => worded(commands.editCondFormats(id, sheet, change, base, usual()));
    edit.readFilters = (sheet) => worded(commands.filters(id, sheet));
    edit.readFilterValues = (sheet, col, locale, table) => worded(commands.filterValues(id, sheet, table ?? null, col, reader(locale ?? usual())));
    edit.filter = (sheet, action, base, locale, table) => {
      const plainAction = action.kind === "on" ? { ...action, selection: plain(action.selection) } : action;
      return worded(commands.filter(id, sheet, table ?? null, plainAction, reader(locale ?? usual()), base));
    };
    Object.assign(edit, replaceCalls(id, worded, usual));
    edit.listPivots = () => worded(commands.pivots(id));
    edit.pivotPanel = (sheet, name) => worded(commands.pivotFields(id, sheet, name));
    edit.createPivot = (pivot, base) => worded(commands.createPivot(id, pivot, base), pivotRefused);
    edit.editPivot = (pivot, base) => worded(commands.editPivot(id, pivot, base), pivotRefused);
    edit.refreshPivot = (sheet, name, base) => worded(commands.refreshPivot(id, sheet, name, base), pivotRefused);
    edit.printLayout = (sheets, overrides, locale) => worded(commands.printLayout(id, { sheets, overrides: overrides ?? null, locale }));
    edit.printPage = (sheets, overrides, locale, page) => worded(commands.printPage(id, { sheets, overrides, locale }, page));
    // Without it the editor has no entry and no dialog for a PDF.
    if (!leftOut?.includes("pdf")) {
      // The page knows no path: the name of the file is what the person reads.
      edit.exportPdf = async (sheets, overrides, locale) => {
        const done = await worded(commands.exportPdf(id, { sheets, overrides, locale }));
        return done && { path: done.name, missingScripts: done.missingScripts };
      };
    }
    edit.savePageSetup = (sheets, overrides, base) => worded(commands.pageSetup(id, sheets, overrides, base));
    edit.tidyInfo = () => worded(commands.tidyInfo(id));
    edit.tidy = (base, own) => worded(commands.tidy(id, own, base));
    edit.numberCheck = () => worded(commands.checkNumbers(id));
    edit.acceptRecalculated = (cells, base) => worded(commands.acceptNumbers(id, cells, base));
    Object.assign(edit, tableCalls(id, worded));
  }
  return edit;
}

/** Of `edit` what a delimited file can hold: values, rows and columns. The editor has no tool for a call that is not there. */
function textCalls(edit: SheetEditTransport, { id, worded, usual }: { id: string; worded: Worded; usual: () => OfficeLocale }): SheetEditTransport {
  const { writeCells, revertOwnerEdit, paste, changeStructure, clearContents, sheetTabs, changeSheets, previewSheetDelete, readSelectionStats } = edit;
  return {
    writeCells,
    revertOwnerEdit,
    paste,
    changeStructure,
    clearContents,
    sheetTabs,
    changeSheets,
    previewSheetDelete,
    readSelectionStats,
    convertText: (encoding, base) => worded(commands.convertText(id, encoding, base)),
    ...replaceCalls(id, worded, usual),
  };
}

const replaceCalls = (id: string, worded: Worded, usual: () => OfficeLocale): Required<Pick<SheetEditTransport, "replaceFind" | "replace">> => ({
  replaceFind: (sheet, query, options, locale) => worded(commands.replaceFind(id, sheet, query, options, locale ?? usual())),
  replace: (sheet, query, replacement, options, cell, base, locale) =>
    worded(commands.replace(id, sheet, { find: query, with: replacement, options, cell: cell && { row: cell.row, col: cell.col } }, base, locale ?? usual())),
});

/** The changes of a file's tables. */
function tableCalls(id: string, worded: Worded): Required<Pick<SheetEditTransport, SheetTableCall>> {
  const change = (sheet: string, table: string, how: TableChange, base: string) => worded(commands.changeTable(id, sheet, table, how, base));
  return {
    addTableRow: (sheet, table, base) => change(sheet, table, { kind: "addRow" }, base),
    expandTable: (sheet, table, row, col, base) => change(sheet, table, { kind: "expand", row, col }, base),
    expandTableRange: (sheet, table, range, base) => change(sheet, table, { kind: "expandRange", range: plain(range) }, base),
    fillTableColumn: (sheet, table, row, col, overwrite, base) => change(sheet, table, { kind: "fillColumn", row, col, overwrite }, base),
    insertTableRows: (sheet, table, row, col, count, below, base) => change(sheet, table, { kind: "insertRows", row, col, count, below }, base),
    deleteTableRows: (sheet, table, range, base) => change(sheet, table, { kind: "deleteRows", range: plain(range) }, base),
    insertTableColumns: (sheet, table, row, col, count, right, base) => change(sheet, table, { kind: "insertColumns", row, col, count, right }, base),
    // The editor asks the person when formulas name the columns: it knows the case by this name.
    deleteTableColumns: (sheet, table, range, allowRefErrors, base) =>
      worded(commands.changeTable(id, sheet, table, { kind: "deleteColumns", range: plain(range), allowRefErrors }, base), (reason) => knownToEditor(reason) || (!allowRefErrors && reason.includes("#REF!"))),
    setTableOptions: (sheet, table, options, base) => change(sheet, table, { kind: "options", options }, base),
    createTable: (sheet, range, hasHeaders, base) => change(sheet, "", { kind: "create", range: plain(range), hasHeaders }, base),
    convertTableToRange: (sheet, table, base) => change(sheet, table, { kind: "convertToRange" }, base),
    resizeTable: (sheet, table, range, base) => change(sheet, table, { kind: "resize", range: plain(range) }, base),
  };
}
