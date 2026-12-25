/**
 * Half an emoji, as cut text brings it along. The clipboard may not pass one on, so a scenario puts
 * it into the field itself. What the file must have is the text without the half: nothing else may
 * be missing, and whole emoji stay.
 */

/** The first half of 😀. */
export const HALF = "\ud83d";

const LONE = /[\ud800-\udfff]/u;

/** Whether `text` has half a character. */
export const hasHalf = (text: string) => LONE.test(text);

/** Puts `text` into `field` as typed; throws when the field does not take the half: the step would prove nothing. */
export function putHalf(field: HTMLInputElement | HTMLTextAreaElement, text: string): void {
  field.focus();
  field.value = text;
  if (!hasHalf(field.value)) throw new Error("the field did not take half an emoji");
  field.setSelectionRange(text.length, text.length);
  field.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: text }));
}
