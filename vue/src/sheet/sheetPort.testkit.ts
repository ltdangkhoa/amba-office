/**
 * Specs only (not published): an in-memory `SheetGridPort` over functions a spec replaces, which
 * filters completions by the file shown when they arrive, as a host does; and `memoryShell`, a
 * whole host of the assembled editor over a workbook in memory.
 */
import { TILE_FLAG_OTHER_VERSION } from "amba-office-render";
import { fakeWorkbook, type FakeSheet } from "../../../render-ts/src/grid/canvasTestKit.testkit";
import type { SheetEditTransport, SheetMenuRequest, SheetPlace, SheetShellPort } from "./sheetEditPorts";
import type { SheetComplete, SheetGridPort, SheetLayoutData, SheetSource } from "./sheetPorts";

export { fakeWorkbook, recordingContext } from "../../../render-ts/src/grid/canvasTestKit.testkit";

export function memoryPort(file: () => string, read: SheetSource, over: Partial<SheetGridPort> = {}) {
  const listeners = new Set<(e: SheetComplete) => void>();
  const port: SheetGridPort = {
    fileKey: file,
    source: () => read,
    async onSheetComplete(cb) {
      listeners.add(cb);
      return () => void listeners.delete(cb);
    },
    fonts: { preload: async () => {}, onLoaded: () => () => {}, request: () => {} },
    ...over,
  };
  /** A whole read of `of` finished. */
  const complete = (e: SheetComplete, of = file()) => {
    if (of === file()) for (const cb of [...listeners]) cb(e);
  };
  return { port, complete };
}

/** Marks a block as a host does when the file is another version than asked for. */
export function markOther(cells: ArrayBuffer): ArrayBuffer {
  const v = new DataView(cells);
  v.setUint16(6, v.getUint16(6, true) | TILE_FLAG_OTHER_VERSION, true);
  return cells;
}

/** A workbook's layout as a host answers it: with its sheet index and file version. */
export function layoutData(book: { layout(name: string | null): Omit<SheetLayoutData, "sheetIndex"> }, name: string | null, over: Partial<SheetLayoutData> = {}, sheetIndex = 0): SheetLayoutData {
  return { ...book.layout(name), sheetIndex, fileVersion: "1:1", ...over };
}

/**
 * A host of `useSheetShell` over `sheets` in memory: writes change the cells and give the file a
 * new version, a revert puts back the cells as they were before the edit. No table writer.
 */
export function memoryShell(sheets: FakeSheet[], over: Partial<SheetShellPort> = {}) {
  const book = fakeWorkbook(sheets);
  let version = 1;
  const before = new Map<string, FakeSheet["cells"][]>();
  /** What the editor reported, in order. */
  const seen = { places: [] as Array<SheetPlace | null>, menus: [] as SheetMenuRequest[], edited: [] as string[], failed: [] as string[] };
  let shown: number | null = null;

  const index = (name: string | null) => Math.max(0, sheets.findIndex((s) => s.name === name));
  const fileVersion = () => `v${version}`;
  function write(change: () => void) {
    const revisionId = `r${version}`;
    before.set(revisionId, sheets.map((s) => [...s.cells]));
    change();
    version++;
    return { fileVersion: fileVersion(), revisionId };
  }
  function put(sheet: string, row: number, col: number, value: string) {
    const s = sheets[index(sheet)];
    s.cells = s.cells.filter((c) => c.row !== row || c.col !== col);
    if (value !== "") s.cells.push({ row, col, value: Number.isNaN(Number(value)) ? value : Number(value) });
  }
  const read = (sheet: string, row: number, col: number) => String(sheets[index(sheet)].cells.find((c) => c.row === row && c.col === col)?.value ?? "");
  const refuse = async (): Promise<never> => {
    throw { kind: "invalid", message: "not in memory" };
  };
  const edit: SheetEditTransport = {
    async writeCells(sheet, cells) {
      const previous = cells.map((c) => ({ ...c, previous: read(sheet, c.row, c.col) }));
      return { ...write(() => cells.forEach((c) => put(sheet, c.row, c.col, c.value))), cells: previous, recalculated: 0 };
    },
    async revertOwnerEdit(revisionId) {
      const was = before.get(revisionId);
      return write(() => was && sheets.forEach((s, i) => (s.cells = was[i])));
    },
    sheetTabs: async () => ({ fileVersion: fileVersion(), sheets: sheets.map((s) => ({ name: s.name, state: "visible", tabColor: null, chart: false })), activeTab: 0 }),
    paste: refuse,
    fill: refuse,
    previewFill: refuse,
    putCells: refuse,
    changeSheets: refuse,
    previewSheetDelete: refuse,
  };
  const { port: grid, complete } = memoryPort(() => "book", {
    layout: async (sheet) => layoutData(book, sheet, { fileVersion: fileVersion() }, index(sheet)),
    tile: async (sheet, r, _locale, asked) => {
      const cells = book.tile(sheet, r.row, r.col, r.rows, r.cols);
      return asked === undefined || asked === fileVersion() ? cells : markOther(cells);
    },
    drawings: async () => ({ drawings: [] }),
  });
  const host: SheetShellPort = {
    grid,
    zoom: { key: () => "book", load: () => null, save: () => {} },
    file: { key: () => "book", has: () => true, editableFormat: () => true, sheetsEditable: () => true, sheetless: () => false, binaryExt: () => null, name: () => "book.xlsx" },
    edit,
    search: { find: async (sheet, query) => book.search(sheet, query), cancel: async () => {} },
    ownCopy: { remember: () => {}, isSameFile: () => false },
    region: async () => null,
    activeSheet: { load: () => shown, save: (i) => (shown = i) },
    text: (key, params) => [key, ...Object.values(params ?? {})].join(" "),
    refusalText: () => null,
    locale: () => "en",
    mac: false,
    dark: () => false,
    placeKey: (p) => JSON.stringify(p),
    lockShownElsewhere: () => false,
    fileVersion: () => undefined,
    busy: () => false,
    locked: () => false,
    readOnlyFormat: () => false,
    placeChanged: (p) => seen.places.push(p),
    openMenu: (r) => seen.menus.push(r),
    cellEdited: (e) => seen.edited.push(`${e.sheet}!${e.row},${e.col}=${e.value}`),
    openFailed: (m) => seen.failed.push(m),
    saveCopy: () => {},
    ...over,
  };
  /** The marks of a sheet are made for the file version `of`: the host says so once more. */
  const marks = (sheet: number, of = fileVersion()) => complete({ sheetIndex: sheet, fileVersion: of, layout: layoutData(book, sheets[sheet].name, { fileVersion: of }, sheet), error: null });
  return { host, seen, read, marks, savedSheet: () => shown };
}
