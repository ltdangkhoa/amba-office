/**
 * What a character is to the word keys and a double click, for text that has no marks from the layout yet
 * (typed, or searched). The same rule as the layout's, over the cases in `tests/fixtures/words.json`.
 */
export type CharClass = "word" | "space" | "other";

const LETTERS = /^[\p{L}\p{N}\p{M}_]+$/u;
const DIGIT = /^\p{Nd}/u;

/** The class of character `i`; `at` gives each, nothing outside the text. An apostrophe between letters and a "."
 * or "," between digits belong to the word: "don't", "1.234,5". */
export function classOf(at: (i: number) => string | undefined, i: number): CharClass {
  const c = at(i) ?? "";
  const between = (kind: RegExp) => kind.test(at(i - 1) ?? "") && kind.test(at(i + 1) ?? "");
  if (LETTERS.test(c) || (/^['’]$/.test(c) && between(LETTERS)) || (/^[.,]$/.test(c) && between(DIGIT))) return "word";
  return /^\s+$/.test(c) ? "space" : "other";
}
