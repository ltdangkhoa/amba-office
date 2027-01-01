/**
 * Data validation as a person sets it, headless: the rule of a cell (`transport.readCellRule`) and the write
 * that gives a range one rule in place of those its cells had, or none (`transport.setValidation`), as one
 * undo step. What is typed into a cell is checked by `createListValidation`.
 */
import { busyNow } from "./busyNow.js";
import type { CondOperator } from "./condFormat.js";
import type { EditWriter } from "./pasteFlow.js";
import { placeHolds, writePlace, type WritePlace } from "./writePlace.js";

/** What a cell may hold; `any` has only an input message. */
export const DATA_KINDS = ["any", "whole", "decimal", "list", "date", "time", "textLength", "custom"] as const;
export type DataKind = (typeof DATA_KINDS)[number];

/** A rule. Values and formulas are as a person types them: `1,5`, `31/12/2026`, `=B1*2`, a list as `Yes, No`. */
export interface DataRule {
  kind: DataKind;
  operator: CondOperator;
  /** The value or lower bound, the list, or the formula. */
  formula1: string;
  /** The upper bound of `between` and `notBetween`. */
  formula2: string;
  allowBlank: boolean;
  /** The cell of a list has an arrow. */
  dropdown: boolean;
  /** The input message shows while the cell is selected. */
  showInput: boolean;
  promptTitle: string;
  prompt: string;
  /** A value that is not allowed is told. */
  showError: boolean;
  errorStyle: "stop" | "warning" | "information";
  errorTitle: string;
  /** Empty for the app's own message. */
  error: string;
}
export interface CellRule {
  /** All the cells with this rule: areas in A1 form, separated by spaces. */
  range: string;
  rule: DataRule;
}

export const newDataRule = (): DataRule => ({
  kind: "any", operator: "between", formula1: "", formula2: "", allowBlank: true, dropdown: true,
  showInput: true, promptTitle: "", prompt: "", showError: true, errorStyle: "stop", errorTitle: "", error: "",
});

/** Whether a rule of this kind compares with one or two values. */
export const dataCompares = (k: DataKind): boolean => k !== "any" && k !== "list" && k !== "custom";
/** Whether the rule has an upper bound too. */
export const dataHasTwo = (r: Pick<DataRule, "kind" | "operator">): boolean => dataCompares(r.kind) && (r.operator === "between" || r.operator === "notBetween");
/** Whether nothing that the rule needs is missing. */
export const dataRuleReady = (r: DataRule): boolean => (r.kind === "any" || !!r.formula1.trim()) && (!dataHasTwo(r) || !!r.formula2.trim());
/** Whether the rule says or checks anything; one that does not is the same as none. */
export const dataRuleSays = (r: DataRule): boolean => r.kind !== "any" || !!(r.prompt.trim() || r.promptTitle.trim());

export interface DataValidationTransport {
  readCellRule(sheet: string, row: number, col: number): Promise<CellRule | null>;
  setValidation(sheet: string, range: string, rule: DataRule | null, baseVersion: string): Promise<{ fileVersion: string; revisionId: string | null }>;
  revertOwnerEdit(revisionId: string, baseVersion: string): Promise<{ fileVersion: string; revisionId: string }>;
}

export interface DataValidationOptions {
  transport: DataValidationTransport;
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

export function createDataValidation(o: DataValidationOptions) {
  const canEdit = () => o.editable() && !o.readOnly() && !o.editing();

  /** Gives `range` of the sheet of `at` the rule, when the file is still as it was then; true when written. */
  async function set(range: string, rule: DataRule | null, at: WritePlace = writePlace(o)): Promise<boolean> {
    if (!placeHolds(o, at)) {
      o.notify("canvas_edit_conflict");
      return false;
    }
    const sheet = at.sheet;
    if (!sheet || !canEdit() || o.saving()) {
      if (sheet || busyNow(o)) o.notify("canvas_edit_busy_notice");
      return false;
    }
    const send = () => o.writer.send((base) => o.transport.setValidation(sheet, range, rule, base));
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

  return { canEdit, here: () => writePlace(o), read: (sheet: string, row: number, col: number) => o.transport.readCellRule(sheet, row, col), set };
}

export type DataValidationEdit = ReturnType<typeof createDataValidation>;
