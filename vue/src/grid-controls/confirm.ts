import { createVNode, render, type AppContext, type VNode } from "vue";
import ConfirmDialog from "./ConfirmDialog.vue";
import PromptDialog from "./PromptDialog.vue";

/** What `ConfirmDialog` asks; the texts are the caller's. */
export interface ConfirmQuestion {
  /** `alert`: OK alone. `confirm`: `cancelLabel` too, and a third answer with `noLabel`. */
  kind: "alert" | "confirm";
  title: string;
  message: string;
  confirmLabel: string;
  noLabel?: string;
  cancelLabel?: string;
  /** Something is lost by the first answer: the dialog starts on Cancel, so Enter alone loses nothing. */
  destructive?: boolean;
  /** The answer the dialog starts on, where another one than the above is the safe one. */
  start?: ConfirmAnswer;
}

export type ConfirmAnswer = "confirm" | "no" | "cancel";

/** What `PromptDialog` asks for: a text, and a check box with `check`. */
export interface PromptQuestion {
  title: string;
  message?: string;
  /** The name of the text box. */
  inputLabel?: string;
  /** The text it starts with, selected. */
  defaultValue?: string;
  /** Shown in the empty text box. */
  placeholder?: string;
  check?: { label: string; checked: boolean };
  confirmLabel: string;
  cancelLabel: string;
}

export interface PromptAnswer {
  value: string;
  /** The check box; false without one. */
  checked: boolean;
}

let last: Promise<unknown> = Promise.resolve();

/** Shows a dialog once those before it are answered. */
function queued<T>(dialog: (answer: (a: T) => void) => VNode, app: AppContext | null | undefined): Promise<T> {
  const answer = last.then(() => show(dialog, app ?? null));
  last = answer.catch(() => {});
  return answer;
}

/**
 * Asks `question` over the window. Questions wait for each other. The dialog is drawn outside
 * the caller's component, so an answer still comes when that one is gone; `app` is the host's
 * app context, for its global components and plugins.
 */
export function askConfirm(question: ConfirmQuestion, app?: AppContext | null): Promise<ConfirmAnswer> {
  return queued<ConfirmAnswer>((onAnswer) => createVNode(ConfirmDialog, { question, onAnswer }), app);
}

/** Asks for a text, as `askConfirm` asks for a yes: null on Cancel. */
export function askPrompt(question: PromptQuestion, app?: AppContext | null): Promise<PromptAnswer | null> {
  return queued<PromptAnswer | null>((onAnswer) => createVNode(PromptDialog, { question, onAnswer }), app);
}

function show<T>(dialog: (answer: (a: T) => void) => VNode, app: AppContext | null): Promise<T> {
  return new Promise((resolve, reject) => {
    const place = document.createElement("div");
    document.body.append(place);
    let open = true;
    const done = (then: () => void) => {
      if (!open) return;
      open = false;
      render(null, place);
      place.remove();
      then();
    };
    const node = dialog((a) => done(() => resolve(a)));
    node.appContext = app;
    try {
      render(node, place);
    } catch (e) {
      done(() => reject(e));
    }
  });
}
