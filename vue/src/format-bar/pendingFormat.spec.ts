// Caret-only formatting (shared by the Word and slide editors): the word a caret is inside, and
// the pending format that waits for typed text and goes away when the caret moves.
import { describe, expect, it } from "vitest";
import { caretWord, isWordChar, pendingAfterEdit, pendingAfterMove, pendingWith, withPending } from "./pendingFormat";

describe("caretWord", () => {
  it("is the word a caret is strictly inside", () => {
    expect(caretWord("Doanh thu quý", 3)).toEqual([0, 5]);
    expect(caretWord("Doanh thu quý", 7)).toEqual([6, 9]);
    expect(caretWord("Doanh thu quý", 12)).toEqual([10, 13]);
  });

  it("is null at a word's edge, in white space and at the paragraph's ends", () => {
    const t = "ab cd";
    for (const at of [0, 2, 3, 5]) expect(caretWord(t, at)).toBeNull();
    expect(caretWord("", 0)).toBeNull();
  });

  it("punctuation breaks a word; digits belong to it", () => {
    expect(caretWord("3-2024", 2)).toBeNull();
    expect(caretWord("3-2024", 4)).toEqual([2, 6]);
    expect(caretWord("it's", 3)).toBeNull();
    expect(caretWord("a_b", 2)).toBeNull();
    expect(isWordChar("ề")).toBe(true);
    expect(isWordChar("-")).toBe(false);
  });

  it("keeps decomposed Vietnamese diacritics in the word and counts code points", () => {
    const nfd = "Việt xyz";
    expect(caretWord(nfd, 3)).toEqual([0, 6]);
    // An astral character counts as one code point.
    expect(caretWord("a😀b ab", 5)).toEqual([4, 6]);
  });
});

describe("pending format", () => {
  type C = { bold?: boolean; italic?: boolean; size?: number };
  const bold: C = { bold: true };

  it("accumulates the changes made at the same caret", () => {
    const p = pendingWith(pendingWith(null, "1", 4, bold), "1", 4, { italic: true });
    expect(p).toEqual({ key: "1", at: 4, len: 0, change: { bold: true, italic: true } });
    // Another place starts over.
    expect(pendingWith(p, "1", 9, { size: 20 })).toEqual({ key: "1", at: 9, len: 0, change: { size: 20 } });
  });

  it("is dropped when the caret moves, kept while it stays or sits after the typed text", () => {
    const p = pendingWith(null, "1", 4, bold);
    expect(pendingAfterMove(p, "1", 4)).toBe(p);
    expect(pendingAfterMove(p, "1", 5)).toBeNull();
    expect(pendingAfterMove(p, "2", 4)).toBeNull();
    const typed = { ...p, len: 3 };
    expect(pendingAfterMove(typed, "1", 7)).toBe(typed);
    expect(pendingAfterMove(typed, "1", 4)).toBeNull();
    expect(pendingAfterMove(null, "1", 4)).toBeNull();
  });

  it("follows typing where it waits, and ends with anything else", () => {
    const p = pendingWith(null, "1", 4, bold);
    const a = pendingAfterEdit(p, "1", { at: 4, inserted: 1, removed: 0 });
    expect(a?.len).toBe(1);
    expect(pendingAfterEdit(a, "1", { at: 5, inserted: 2, removed: 0 })?.len).toBe(3);
    // Typing elsewhere, a delete, a replace of a selection, another paragraph.
    expect(pendingAfterEdit(a, "1", { at: 0, inserted: 1, removed: 0 })).toBeNull();
    expect(pendingAfterEdit(a, "1", { at: 5, inserted: 0, removed: 1 })).toBeNull();
    expect(pendingAfterEdit(a, "1", { at: 5, inserted: 1, removed: 1 })).toBeNull();
    expect(pendingAfterEdit(a, "2", { at: 5, inserted: 1, removed: 0 })).toBeNull();
  });

  it("shows on the readout while it waits", () => {
    const patch = (f: { bold: boolean }, c: { bold?: boolean }) => ({ ...f, ...c });
    expect(withPending({ bold: false }, pendingWith(null, "1", 0, bold), patch)).toEqual({ bold: true });
    expect(withPending({ bold: false }, null, patch)).toEqual({ bold: false });
  });
});
