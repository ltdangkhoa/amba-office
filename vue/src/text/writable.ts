/** Typed text as a file can hold it. */

// What XML 1.0 has no place for, and half an emoji: with `u` the range of the halves matches a lone one only.
// eslint-disable-next-line no-control-regex
const UNWRITABLE = /[\x00-\x08\x0e-\x1f\ud800-\udfff\ufffe\uffff]/gu;

/** `text` as a file can hold it: the engine leaves out the same characters
 * (`typed_text_cases.json`), and a command that is sent half an emoji is refused as a whole.
 * U+000B and U+000C, the line and page break of other programs, become `lineBreak`. */
export function writableText(text: string, lineBreak = "\n"): string {
  return text.replace(/[\v\f]/g, lineBreak).replace(UNWRITABLE, "");
}

/** Where the UTF-16 offset `at` of `text` is in `writableText(text)`. */
export const writableAt = (text: string, at: number) => writableText(text.slice(0, at)).length;
