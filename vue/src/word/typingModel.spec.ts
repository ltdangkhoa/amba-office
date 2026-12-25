// The typing model steps and deletes whole graphemes (Vietnamese NFD, emoji), word
// deletes, links, paste.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { breakInside, deleteAt, pasteText, shiftBreaks, shiftLinks, stepGrapheme, stepWordIn, touchesField, touchesLink, utf16ToCp, writableAt, writableText } from "./typingModel";

const NFD = "Tiếng Việt";

// The engine's test reads the same list (`xml_chars_tests.rs`).
const CASES: { name: string; text: string; kept: string; caret: [number, number] }[] = JSON.parse(readFileSync(resolve(import.meta.dirname, "../../../tests/fixtures/typed_text_cases.json"), "utf8")).cases;
/** The UTF-16 units of a case as text, `br` being `lineBreak`. */
const units = (hex: string, lineBreak = "\n") => hex.split(" ").filter(Boolean).map((u) => (u === "br" ? lineBreak : String.fromCharCode(parseInt(u, 16)))).join("");

describe("what a file cannot hold", () => {
  it.each(CASES)("$name", ({ text, kept, caret }) => {
    for (const br of ["\n", "\u000b"]) expect(writableText(units(text), br)).toBe(units(kept, br));
    expect(writableAt(units(text), caret[0])).toBe(caret[1]);
    // The command's JSON has no half of an emoji, which would refuse it.
    expect(JSON.stringify(writableText(units(text)))).not.toMatch(/\\ud[89a-f]/i);
    expect(pasteText(units(text)).text).toBe(units(kept).replace(/\r/g, "\n").replace(/\n+$/, ""));
  });
});

describe("typing model", () => {
  it("steps and deletes a Vietnamese letter with its marks as one character", () => {
    expect(stepGrapheme(NFD, 5, -1)).toBe(2);
    expect(stepGrapheme(NFD, 2, 1)).toBe(5);
    expect(deleteAt({ text: NFD, caret: 5 }, -1, "char")).toEqual({ text: "Ting Việt", caret: 2 });
    expect(deleteAt({ text: "a😀b", caret: 1 }, 1, "char")).toEqual({ text: "ab", caret: 1 });
    expect(deleteAt({ text: "ab", caret: 0 }, -1, "char")).toBeNull();
    expect(deleteAt({ text: "ab", caret: 2 }, 1, "char")).toBeNull();
  });

  it("deletes a word back and forward, as ⌥⌫ and ⌥⌦", () => {
    const text = "doanh thu tăng.";
    expect(deleteAt({ text, caret: 9 }, -1, "word")).toEqual({ text: "doanh  tăng.", caret: 6 });
    expect(deleteAt({ text, caret: 5 }, 1, "word")).toEqual({ text: "doanh tăng.", caret: 5 });
    expect(stepWordIn(NFD, Array.from(NFD).length, -1)).toBe(8);
    expect([stepWordIn("giá 1.234,5 đồng", 11, -1), stepWordIn("giá 1.234,5 đồng", 4, 1)]).toEqual([4, 11]);
  });

  it("keeps links in code points and refuses edits across their edges", () => {
    const text = "Xem 😀 trang nhé";
    const links = utf16ToCp(text, [[7, 12]]);
    expect(links).toEqual([[6, 11]]);
    // Typing at the edges or inside, and ranges inside or beside it, are fine.
    expect(touchesLink(links, 11, 11)).toBe(false);
    expect(touchesLink(links, 7, 9)).toBe(false);
    expect(touchesLink(links, 2, 3)).toBe(false);
    expect(touchesLink(links, 10, 12)).toBe(true);
    expect(touchesLink(links, 5, 7)).toBe(true);
    expect(shiftLinks(links, 0, 1, 3)).toEqual([[8, 13]]);
  });

  it("refuses edits into a field's result, never beside it", () => {
    const fields: [number, number][] = [[5, 6]];
    expect(touchesField(fields, 5, 5)).toBe(false);
    expect(touchesField(fields, 6, 6)).toBe(false);
    expect(touchesField(fields, 4, 5)).toBe(false);
    expect(touchesField(fields, 5, 6)).toBe(true);
    expect(touchesField([[2, 7]], 4, 4)).toBe(true);
    expect(touchesField(undefined, 4, 4)).toBe(false);
  });

  it("pastes one line; trailing line breaks are dropped, inner ones refused", () => {
    expect(pasteText("abc\r\n")).toEqual({ text: "abc", lines: false });
    expect(pasteText("a\nb").lines).toBe(true);
  });
});

describe("breaks in a typed paragraph", () => {
  it("move as the file moves them: typed text at a break goes before it", () => {
    expect(shiftBreaks([3], 3, 3, 2)).toEqual([5]);
    expect(shiftBreaks([3], 1, 2, 0)).toEqual([2]);
    // Deleting right after it or right before it leaves it at the cut.
    expect(shiftBreaks([3], 3, 5, 0)).toEqual([3]);
    expect(shiftBreaks([3], 1, 3, 0)).toEqual([1]);
    expect(shiftBreaks([3], 4, 6, 1)).toEqual([3]);
  });

  it("a range with a break strictly inside it is refused", () => {
    expect(breakInside([3], 1, 5)).toBe(true);
    expect(breakInside([3], 3, 5)).toBe(false);
    expect(breakInside([3], 1, 3)).toBe(false);
  });
});
