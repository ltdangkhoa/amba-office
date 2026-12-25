// The words of a text, over the cases shared with the caret model in Rust. Places count characters.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { findAllText } from "./quote";
import { classOf } from "./words";

const cases = JSON.parse(readFileSync(resolve(import.meta.dirname, "../../../tests/fixtures/words.json"), "utf8")) as { text: string; words: [number, number][] }[];

describe("the words of a text", () => {
  it.each(cases)("$text", ({ text, words }) => {
    const chars = [...text];
    const word = (i: number) => classOf((k) => chars[k], i) === "word";
    const edges = [...chars, ""].flatMap((_, i) => (word(i) !== word(i - 1) ? [i] : []));
    expect(edges).toEqual(words.flat());
  });

  it("a whole word is not found inside a number", () => {
    const whole = (q: string) => findAllText("1.234 và 234, 1", q, { wholeWord: true });
    expect([whole("234"), whole("1"), whole("1.234"), whole(".")]).toEqual([[[9, 12]], [[14, 15]], [[0, 5]], []]);
  });
});
