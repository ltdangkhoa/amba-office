/**
 * Defined names, headless: the names of the workbook (`transport.readNames`), what a text typed into the name box
 * means, and the changes (`transport.editName`), each one write and one undo step.
 */
import { busyNow } from "./busyNow.js";
import type { EditWriter } from "./pasteFlow.js";
import { rectOf } from "./formulaRefs.js";
import { placeHolds, writePlace, type WritePlace } from "./writePlace.js";

export interface NameItem {
  name: string;
  /** The sheet it is local to; null for one of the whole workbook. */
  sheet: string | null;
  /** What it stands for, as it is typed: `=Data!$B$2:$B$13` or `=0.1`. */
  refersTo: string;
  /** The cells it stands for; null for a value, a formula and cells that are not there. */
  target: { sheet: string; range: string } | null;
}

/** A change of one name. `on` is the shown sheet, for a reference without one. Formulas follow another name. */
export type NameChange =
  | { change: "add"; name: string; sheet: string | null; refersTo: string; on: string }
  | { change: "edit"; name: string; sheet: string | null; to: string; refersTo: string; on: string }
  | { change: "delete"; name: string; sheet: string | null };

const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

/** The name `text` as a formula of `sheet` reads it: the sheet's own before the workbook's. */
export function findName(names: readonly NameItem[], text: string, sheet: string | undefined): NameItem | undefined {
  const all = names.filter((n) => same(n.name, text.trim()));
  return all.find((n) => n.sheet !== null && n.sheet === sheet) ?? all.find((n) => n.sheet === null);
}

/** The name that stands for just the cells `range` (`B2` or `A1:C3`) of `sheet`, if there is one. */
export function nameOfCells(names: readonly NameItem[], sheet: string | undefined, range: string): NameItem | undefined {
  return names.find((n) => n.target?.sheet === sheet && n.target?.range === range && findName(names, n.name, sheet) === n);
}

/** `text` as a place: cells, whole rows or columns, of a sheet when it names one (`'Q 1'!B2:C4`). */
export function typedPlace(text: string): { sheet: string | null; range: string } | null {
  const m = /^(?:'((?:[^']|'')+)'!|([^'!]+)!)?(\$?[A-Za-z]{1,3}\$?\d{1,7}(?::\$?[A-Za-z]{1,3}\$?\d{1,7})?|\$?[A-Za-z]{1,3}:\$?[A-Za-z]{1,3}|\$?\d{1,7}:\$?\d{1,7})$/.exec(text.trim());
  if (!m) return null;
  let range = m[3].replace(/\$/g, "").toUpperCase();
  const [a, z] = range.split(":");
  if (/^[A-Z]+$/.test(a)) range = `${a}1:${z}1048576`;
  else if (/^\d+$/.test(a)) range = `A${a}:XFD${z}`;
  return rectOf(range) ? { sheet: m[1]?.replace(/''/g, "'") ?? m[2] ?? null, range } : null;
}

/** Whether `text` may be a name: a letter, `_` or `\` first, no cell and no reference like `R1C1`. */
export function canBeName(text: string): boolean {
  const t = text.trim();
  return t.length <= 255 && /^[\p{L}_\\][\p{L}\p{M}\p{N}_.\\]*$/u.test(t) && !typedPlace(t) && !/^(R\d*(C\d*)?|C\d*)$/i.test(t);
}

export interface DefinedNamesTransport {
  readNames(): Promise<NameItem[]>;
  editName(change: NameChange, baseVersion: string): Promise<{ fileVersion: string; revisionId: string | null }>;
  revertOwnerEdit(revisionId: string, baseVersion: string): Promise<{ fileVersion: string; revisionId: string }>;
}

export interface DefinedNamesOptions {
  transport: DefinedNamesTransport;
  writer: EditWriter;
  sheetName: () => string | undefined;
  /** What the file is now (`WritePlaceOptions.fileMark`). */
  fileMark?: () => string;
  editable: () => boolean;
  /** Read-only for now (another writer at work, a refused write's pause). */
  readOnly: () => boolean;
  /** A cell editor is open. */
  editing: () => boolean;
  saving: () => boolean;
  notify: (key: "canvas_edit_busy_notice" | "canvas_edit_conflict") => void;
}

export function createDefinedNames(o: DefinedNamesOptions) {
  const canEdit = () => o.editable() && !o.readOnly() && !o.editing();

  /** Makes the change when the file is still as it was at `at`; true when written. */
  async function change(to: NameChange, at: WritePlace = writePlace(o)): Promise<boolean> {
    if (!placeHolds(o, at)) {
      o.notify("canvas_edit_conflict");
      return false;
    }
    const sheet = at.sheet;
    if (!sheet || !canEdit() || o.saving()) {
      if (sheet || busyNow(o)) o.notify("canvas_edit_busy_notice");
      return false;
    }
    const send = () => o.writer.send((base) => o.transport.editName(to, base));
    const done = await send();
    if (!done) return false;
    let revision = done.revisionId;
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
    return true;
  }

  return { canEdit, here: () => writePlace(o), read: () => o.transport.readNames(), change };
}

export type DefinedNamesEdit = ReturnType<typeof createDefinedNames>;
