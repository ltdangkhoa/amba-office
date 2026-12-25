/**
 * The sheet tabs of a spreadsheet grid, headless:
 *
 * - the tab list read from the file (`transport.sheetTabs`: names, hidden sheets, tab colours)
 *   while the file may be edited; before it has loaded, for a file the host cannot list (CSV,
 *   TSV) and after a failed read, the host's parsed sheets stand in, all visible;
 * - Excel's sheet-name rules (`sheetNameProblem`);
 * - the owner's sheet changes (add after the active sheet like Excel's "+", insert before it like
 *   Excel's Shift+F11, rename, delete, duplicate, move, hide, unhide, tab colour),
 *   each one owner write through the host's writer (`transport.changeSheets`: conflict reloads,
 *   busy turns the grid read-only) recorded as one undo step: undo reverts the revision and
 *   reads the list again, redo runs the change again;
 * - the delete preview (`transport.previewSheetDelete`: the `#REF!` a delete would leave).
 *
 * The host's active sheet index indexes `names()`: every sheet in file order, hidden ones
 * included. A hidden sheet is never active, as in Excel: after every read and change the
 * first visible sheet is selected when the active one is hidden. "Very hidden" sheets are never
 * listed for the owner (`listed()`, `hidden()`) and never unhidden, as in Excel's Unhide dialog.
 *
 * Framework-free: plain state announced through `onChange`; notices and name problems are keys
 * for the host to translate.
 */
import { busyNow } from "./busyNow.js";
import { binaryEditOff, type BinaryEditOffKey, type SheetOp, type SheetTab, type SheetTabsTransport } from "./editTransport.js";
import type { EditWriter } from "./pasteFlow.js";

/**
 * The limit on a sheet name, in characters counted as code points (an emoji or a letter with a
 * combining mark counts per code point), as the xlsx engine counts. Excel counts UTF-16 units,
 * so a name with characters outside the BMP (most emoji) may pass here and be cut by Excel.
 */
export const SHEET_NAME_MAX = 31;
/** The characters Excel refuses in a sheet name. */
export const SHEET_NAME_FORBIDDEN = /[:\\/?*[\]]/;

/** Why a name cannot name a sheet. */
export type SheetNameProblem = "sheet_name_empty" | "sheet_name_too_long" | "sheet_name_chars" | "sheet_name_apostrophe" | "sheet_name_reserved" | "sheet_name_taken";

/**
 * Why `name` cannot name a sheet (Excel's rules), or null; `others` are the other sheets. The
 * rules, in order: not blank, at most 31 characters, none of `: \ / ? * [ ]`, no apostrophe at
 * either end, not "History" (any case), and unique ignoring case.
 */
export function sheetNameProblem(name: string, others: readonly string[]): SheetNameProblem | null {
  if (!name.trim()) return "sheet_name_empty";
  if ([...name].length > SHEET_NAME_MAX) return "sheet_name_too_long";
  if (SHEET_NAME_FORBIDDEN.test(name)) return "sheet_name_chars";
  if (name.startsWith("'") || name.endsWith("'")) return "sheet_name_apostrophe";
  if (name.toLowerCase() === "history") return "sheet_name_reserved";
  const low = name.toLowerCase();
  if (others.some((o) => o.toLowerCase() === low)) return "sheet_name_taken";
  return null;
}

/** A parsed sheet: all the tabs need of it is its name. */
export interface ParsedSheet {
  name: string;
}

/** The tabs of parsed sheets (no file list yet, or a CSV/TSV file): visible, uncoloured, grids. */
export function parsedSheetTabs(sheets: readonly ParsedSheet[]): SheetTab[] {
  return sheets.map((s) => ({ name: s.name, state: "visible", tabColor: null, chart: false }));
}

/** Excel's name for a new sheet: `SheetN` from the sheet count + 1 up, the first not taken (ignoring case). */
export function newSheetName(names: readonly string[]): string {
  const taken = new Set(names.map((n) => n.toLowerCase()));
  for (let n = names.length + 1; ; n++) if (!taken.has(`sheet${n}`)) return `Sheet${n}`;
}

/** The parts of a key event the sheet keys read (a DOM `KeyboardEvent` fits). */
export interface SheetTabsKey {
  key: string;
  shiftKey: boolean;
  altKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
}

/** The sheet key of `e`: Shift+F11 inserts a sheet before the active one (Excel), else null. */
export function sheetTabsKeyAction(e: SheetTabsKey): "insertBefore" | null {
  return e.key === "F11" && e.shiftKey && !e.altKey && !e.ctrlKey && !e.metaKey ? "insertBefore" : null;
}

/** The position in `tabs` of the visible neighbour of `name` ("move left/right"; hidden sheets are skipped), or null. */
export function sheetNeighbourPosition(tabs: readonly SheetTab[], name: string, dir: -1 | 1): number | null {
  const v = tabs.filter((t) => t.state === "visible").map((t) => t.name);
  const i = v.indexOf(name);
  const n = v[i + dir];
  return i < 0 || n === undefined ? null : tabs.findIndex((t) => t.name === n);
}

/** The notices of the sheet changes; the done notices take `{ name }`. */
export type SheetTabsNoticeKey = "canvas_edit_busy_notice" | "sheet_added" | "sheet_renamed" | "sheet_deleted" | "sheet_duplicated" | "sheet_hidden" | "sheet_unhidden";

export interface SheetTabModelState {
  /** The list read from the file, or null while the parsed sheets stand in. */
  readonly fromFile: readonly SheetTab[] | null;
}

export interface SheetTabModelOptions {
  transport: SheetTabsTransport;
  writer: EditWriter;
  /** Whether the host can reach the file now. */
  hasFile: () => boolean;
  /** The owner may change this file's sheets (a workbook the engine can write). */
  editable: () => boolean;
  /** The file's name or path: its extension says which changes a binary save refuses. */
  fileName: () => string;
  /** The host's parsed sheets. */
  parsed: () => readonly ParsedSheet[];
  /** The host's active sheet index (into `names()`), and its setter. */
  activeSheet: () => number;
  setActiveSheet: (index: number) => void;
  /** The grid is read-only (another writer has the file), a cell is being typed, a write is saving. */
  readOnly: () => boolean;
  editing: () => boolean;
  saving: () => boolean;
  notify: (key: SheetTabsNoticeKey, params?: Record<string, string | number>) => void;
}

export interface SheetTabModel {
  state(): SheetTabModelState;
  /** Calls `fn` after every change; returns the unsubscribe. */
  onChange(fn: (s: SheetTabModelState) => void): () => void;
  /** Every sheet in file order (the file's list, else the parsed sheets). */
  tabs(): SheetTab[];
  names(): string[];
  visible(): SheetTab[];
  /** The sheets the owner may unhide: hidden ones, never "very hidden" (Excel's Unhide dialog). */
  hidden(): SheetTab[];
  /** The sheets a sheet list shows: visible and hidden ones in file order, never "very hidden". */
  listed(): SheetTab[];
  /** The file uses "very hidden" (never written, listed or unhidden here). */
  usesVeryHidden(): boolean;
  /** The active sheet's name (the first sheet's when the index is out of range). */
  activeName(): string | undefined;
  /** A sheet change may start now. */
  canEdit(): boolean;
  /** Makes `name` the active sheet (nothing when there is none). */
  select(name: string): void;
  /** Reads the list again (a new file or version); only the newest answer counts. */
  load(): Promise<void>;
  /** Runs `ops` as one owner write with its undo step; true when written. */
  run(ops: SheetOp[], done?: SheetTabsNoticeKey, params?: Record<string, string | number>): Promise<boolean>;
  /** The `#REF!` count deleting `name` would leave, or the host's refusal message. */
  refErrorsIfDeleted(name: string): Promise<{ count: number } | { refused: string }>;
  position(name: string): number;
  neighbourPosition(name: string, dir: -1 | 1): number | null;
  /** Adds a sheet after the active one (Excel's "+"). */
  add(): Promise<boolean>;
  /** Inserts a new sheet before `sheet` (default: the active one), as Excel's Shift+F11; one undo step. */
  insertBefore(sheet?: string): Promise<boolean>;
  /** The sheet keys (`sheetTabsKeyAction`); true when handled (the host prevents the default). */
  handleKey(e: SheetTabsKey): boolean;
  /** Renames `sheet` (nothing for the same name). */
  rename(sheet: string, to: string): Promise<boolean>;
  remove(sheet: string): Promise<boolean>;
  duplicate(sheet: string): Promise<boolean>;
  /** Moves `sheet` to position `to` (nothing when it is there). */
  move(sheet: string, to: number): Promise<boolean>;
  hide(sheet: string): Promise<boolean>;
  /** Shows a hidden sheet again; a "very hidden" or visible one is refused (false, nothing written). */
  unhide(sheet: string): Promise<boolean>;
  setColor(sheet: string, color: string | null): Promise<boolean>;
  /** Why hide/show or a tab colour is off for this binary workbook (it would refuse the save), or null. */
  off(edit: "hide" | "color"): { key: BinaryEditOffKey; params: { ext: string } } | null;
}

/** The message of a rejection: its `message` field, else its text. */
function messageOf(e: unknown): string {
  return e && typeof e === "object" && "message" in e ? String((e as { message: unknown }).message) : String(e);
}

export function createSheetTabs(o: SheetTabModelOptions): SheetTabModel {
  let s: SheetTabModelState = { fromFile: null };
  const listeners = new Set<(s: SheetTabModelState) => void>();
  function setList(fromFile: readonly SheetTab[] | null) {
    s = { fromFile };
    for (const fn of listeners) fn(s);
  }

  const tabs = (): SheetTab[] => (s.fromFile ? [...s.fromFile] : parsedSheetTabs(o.parsed()));
  const names = () => tabs().map((t) => t.name);
  const visible = () => tabs().filter((t) => t.state === "visible");
  const activeName = () => {
    const n = names();
    return n[o.activeSheet()] ?? n[0];
  };
  const canEdit = () => o.editable() && !o.readOnly() && !o.editing() && !o.saving();

  function select(name: string) {
    const i = names().indexOf(name);
    if (i >= 0) o.setActiveSheet(i);
  }

  /** The shown sheet must be a visible one. */
  function keepVisible() {
    const t = tabs()[o.activeSheet()];
    if (t && t.state === "visible") return;
    const first = visible()[0];
    if (first) select(first.name);
  }

  let loads = 0;
  async function load() {
    const mine = ++loads;
    if (!o.hasFile() || !o.editable()) {
      setList(null);
      return;
    }
    try {
      const list = await o.transport.sheetTabs();
      if (mine !== loads) return;
      const shown = activeName();
      setList(list.sheets);
      if (shown !== undefined && names().includes(shown)) select(shown);
      keepVisible();
    } catch {
      // An unreadable file, or a host without the list: the parsed sheets stay.
      if (mine === loads) setList(null);
    }
  }

  /** Applies a change's result: the new list, then the sheet it selects. */
  function apply(sheets: SheetTab[], active: string) {
    setList(sheets);
    select(active);
    keepVisible();
  }

  async function run(ops: SheetOp[], done?: SheetTabsNoticeKey, params?: Record<string, string | number>): Promise<boolean> {
    if (!canEdit()) {
      if (busyNow(o)) o.notify("canvas_edit_busy_notice");
      return false;
    }
    const before = activeName();
    const renaming = ops.find((x) => x.kind === "rename");
    // A renamed or deleted sheet: what pointed at its cells by its name has lost them.
    const moves = ops.flatMap((x) => (x.kind === "rename" ? [x.sheet, x.to] : x.kind === "delete" ? [x.sheet] : []));
    const send = () => o.writer.send((base) => o.transport.changeSheets(ops, base));
    const res = await send();
    if (!res) {
      void load();
      return false;
    }
    apply(res.sheets, res.active);
    if (done) o.notify(done, params);
    let revision = res.revisionId;
    if (revision) {
      o.writer.record({
        sheet: res.active,
        cells: [],
        wide: true,
        ...(moves.length ? { moves } : {}),
        ...(renaming ? { renamed: { from: renaming.sheet, to: renaming.to } } : {}),
        replay: async (side) => {
          if (side === "before") {
            const id = revision;
            if (!id) return false;
            const r = await o.writer.send((base) => o.transport.revertOwnerEdit(id, base));
            if (!r) return false;
            await load();
            if (before !== undefined && names().includes(before)) select(before);
            keepVisible();
            return true;
          }
          const again = await send();
          if (!again) return false;
          revision = again.revisionId;
          apply(again.sheets, again.active);
          return true;
        },
      });
    }
    return true;
  }

  async function refErrorsIfDeleted(name: string): Promise<{ count: number } | { refused: string }> {
    if (!o.hasFile()) return { count: 0 };
    try {
      return { count: (await o.transport.previewSheetDelete(name)).refErrors };
    } catch (e) {
      return { refused: messageOf(e) };
    }
  }

  const position = (name: string) => names().indexOf(name);

  function insertBefore(sheet = activeName()): Promise<boolean> {
    const at = sheet === undefined ? -1 : position(sheet);
    if (sheet === undefined || at < 0) return Promise.resolve(false);
    // Added after it, then moved to its place: one owner write, one undo step.
    const name = newSheetName(names());
    return run(
      [
        { kind: "add", after: sheet, name },
        { kind: "move", sheet: name, to: at },
      ],
      "sheet_added",
    );
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    tabs,
    names,
    visible,
    hidden: () => tabs().filter((t) => t.state === "hidden"),
    listed: () => tabs().filter((t) => t.state !== "veryHidden"),
    usesVeryHidden: () => tabs().some((t) => t.state === "veryHidden"),
    activeName,
    canEdit,
    select,
    load,
    run,
    refErrorsIfDeleted,
    position,
    neighbourPosition: (name, dir) => sheetNeighbourPosition(tabs(), name, dir),
    add: () => run([{ kind: "add", after: activeName() }], "sheet_added"),
    insertBefore,
    handleKey(e) {
      if (sheetTabsKeyAction(e) !== "insertBefore" || !o.editable()) return false;
      void insertBefore();
      return true;
    },
    rename: (sheet, to) => (sheet === to ? Promise.resolve(false) : run([{ kind: "rename", sheet, to }], "sheet_renamed", { name: to })),
    remove: (sheet) => run([{ kind: "delete", sheet }], "sheet_deleted", { name: sheet }),
    duplicate: (sheet) => run([{ kind: "duplicate", sheet }], "sheet_duplicated", { name: sheet }),
    move: (sheet, to) => (position(sheet) === to ? Promise.resolve(false) : run([{ kind: "move", sheet, to }])),
    hide: (sheet) => run([{ kind: "hide", sheet }], "sheet_hidden", { name: sheet }),
    unhide: (sheet) => (tabs().find((t) => t.name === sheet)?.state === "hidden" ? run([{ kind: "unhide", sheet }], "sheet_unhidden", { name: sheet }) : Promise.resolve(false)),
    setColor: (sheet, color) => run([{ kind: "tabColor", sheet, color }]),
    off: (edit) => binaryEditOff(o.fileName(), edit),
  };
}
