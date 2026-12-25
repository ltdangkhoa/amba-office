/**
 * The app's one confirm / alert dialog (`ConfirmDialog`, mounted in App.vue) as QA reads and
 * answers it: list validation alerts (Excel parity 1), delete confirms and the like.
 */
import { click, frames, waitFor } from "./dom";

export interface ShownDialog {
  el: HTMLElement;
  /** `confirm` (two or three buttons) or `alert` (OK only). */
  kind: string;
  /** Title and message as shown. */
  text: string;
  confirmLabel: string;
  /** The middle answer of a dialog with three buttons, else null. */
  noLabel: string | null;
  cancelLabel: string | null;
}

/** The dialog shown now, or null. */
export function shownDialog(): ShownDialog | null {
  const el = document.querySelector<HTMLElement>('[data-testid="confirm-dialog"]');
  if (!el) return null;
  const label = (id: string) => el.querySelector<HTMLElement>(`[data-testid="${id}"]`)?.textContent?.trim() ?? null;
  return { el, kind: el.dataset.kind ?? "", text: el.textContent ?? "", confirmLabel: label("confirm-dialog-confirm") ?? "", noLabel: label("confirm-dialog-no"), cancelLabel: label("confirm-dialog-cancel") };
}

/** Waits for the dialog. */
export function waitDialog(what: string, timeout = 6000): Promise<ShownDialog> {
  return waitFor(() => shownDialog(), what, timeout);
}

/** Clicks the dialog's confirm (OK / Yes), no (No, of three buttons) or cancel (the other of two) button and waits until it is gone. */
export async function answerDialog(button: "confirm" | "no" | "cancel"): Promise<void> {
  const d = await waitDialog("the dialog to answer");
  const b = d.el.querySelector<HTMLElement>(`[data-testid="confirm-dialog-${button}"]`);
  if (!b) throw new Error(`the dialog has no ${button} button`);
  click(b);
  await waitFor(() => !shownDialog(), "the dialog to close", 4000);
  await frames(2);
}
