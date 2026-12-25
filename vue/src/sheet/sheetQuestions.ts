/**
 * The questions the sheet's tools ask before they write: a typed range, a typed range with a check
 * box, and yes or no. A host with dialogs of its own answers them (`SheetQuestions`); any other gets
 * the package's (`sheetQuestions`).
 */
import type { AppContext } from "vue";
import { askConfirm, askPrompt } from "../grid-controls";

export interface SheetQuestion {
  title: string;
  message?: string;
  confirmLabel: string;
  cancelLabel: string;
  /** The answer deletes or breaks something: a dialog starts on Cancel. */
  destructive?: boolean;
}

export interface SheetPromptQuestion extends Omit<SheetQuestion, "destructive"> {
  /** The name of the text box. */
  inputLabel: string;
  defaultValue: string;
  /** Shown in the empty box. */
  placeholder?: string;
}

export interface SheetPromptCheckQuestion extends SheetPromptQuestion {
  checkLabel: string;
  /** The box starts ticked. */
  checked: boolean;
}

export interface SheetQuestions {
  /** False on Cancel. */
  confirm(question: SheetQuestion): Promise<boolean>;
  /** The typed text, null on Cancel. */
  prompt(question: SheetPromptQuestion): Promise<string | null>;
  /** The typed text and the box, null on Cancel. */
  promptCheck(question: SheetPromptCheckQuestion): Promise<{ value: string; checked: boolean } | null>;
}

/** The package's own dialogs, over the window; `app` is the host's app context. */
export function sheetQuestions(app?: AppContext | null): SheetQuestions {
  return {
    confirm: async ({ message = "", ...q }) => (await askConfirm({ kind: "confirm", message, ...q }, app)) === "confirm",
    prompt: async (q) => (await askPrompt(q, app))?.value ?? null,
    promptCheck: ({ checkLabel, checked, ...q }) => askPrompt({ ...q, check: { label: checkLabel, checked } }, app),
  };
}
