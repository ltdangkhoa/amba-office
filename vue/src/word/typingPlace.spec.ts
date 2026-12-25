// Where a paragraph is in a later version of the file, told by those around it.
import { describe, expect, it } from "vitest";
import { followParagraph } from "./typingPlace";

describe("followParagraph", () => {
  const was = (texts: string[], at: number) => ({ texts, at });

  it("follows the paragraph past what was added, removed or changed around it", () => {
    expect(followParagraph(was(["a", "b", "c"], 1), "b", ["a", "b", "x"])).toBe(1);
    expect(followParagraph(was(["a", "b", "c"], 1), "b", ["x", "y", "a", "b", "c"])).toBe(3);
    expect(followParagraph(was(["a", "b", "c", "d"], 1), "b", ["x", "b", "c", "y", "z"])).toBe(1);
    expect(followParagraph(was(["a", "c", "b", "d"], 2), "b", ["x", "y", "c", "b", "z"])).toBe(3);
  });

  it("names the paragraph that took its place, and none when it is gone", () => {
    expect(followParagraph(was(["a", "b", "c"], 1), "b", ["a", "B", "c"])).toBe(1);
    expect(followParagraph(was(["a", "b", "c"], 1), "b", ["a", "c"])).toBeNull();
  });

  it("changes above and below: one text like it is not enough, a paragraph beside it has to stand too", () => {
    expect(followParagraph(was(["a", "b", "c"], 1), "b", ["x", "b", "y", "z"])).toBeNull();
    expect(followParagraph(was(["h", "A", "5", "B", "7", "s"], 2), "5", ["h", "B", "5", "s"])).toBeNull();
    expect(followParagraph(was(["h", "A", "5", "", "B", "7", "", "s"], 2), "5", ["h", "B", "5", "", "s"])).toBeNull();
    expect(followParagraph(was(["h", "A", "5", "A", "7", "s"], 2), "5", ["A", "8", "A", "5", "S"])).toBeNull();
  });

  it("more than one change: also where the paragraphs up to it or after it are as they were", () => {
    // Two changes below: nothing of one kind beside it.
    expect(followParagraph(was(["", "b", "", "c", "d"], 1), "b", ["", "b", "", "x", "y", "z"])).toBeNull();
    expect(followParagraph(was(["7", "b", "7", "c", "d"], 1), "b", ["7", "b", "7", "x", "y", "z"])).toBeNull();
    // Changed on both sides, and so was what is there now: it may be another paragraph.
    expect(followParagraph(was(["a", "c", "b", "d", "e"], 2), "b", ["a", "C", "B", "D", "e"])).toBeNull();
    // A paragraph beside it stands, also past empty ones.
    expect(followParagraph(was(["a", "b", "", "c", "d"], 1), "b", ["a", "b", "", "x", "y", "z"])).toBe(1);
    expect(followParagraph(was(["t", "a", "", "b", "c", "d"], 3), "b", ["T", "a", "", "b", "x", "y", "z"])).toBe(3);
    expect(followParagraph(was(["t", "a", "", "b", "c", "d"], 3), "b", ["T", "a", "", "", "b", "x", "y", "z"])).toBeNull();
  });

  it("one change is followed without a paragraph beside it", () => {
    expect(followParagraph(was(["7", "b", "7", "c"], 1), "b", ["7", "b", "7", "x", "y", "c"])).toBe(1);
    expect(followParagraph(was(["7", "b", "7", "cd"], 1), "b", ["7", "b", "7", "c", "d"])).toBe(1);
    expect(followParagraph(was(["", "b", "", "c", "d"], 1), "b", ["", "", "c", "d", "b"])).toBe(4);
    expect(followParagraph(was(["", "a", "b", "", "c"], 2), "b", ["", "b", "", "c", "a"])).toBe(1);
  });

  it("one of several empty paragraphs is found only by those around it", () => {
    expect(followParagraph(was(["a", "", "b", ""], 3), "", ["x", "a", "", "b", ""])).toBe(4);
    expect(followParagraph(was(["a", "", "b", "", "c"], 1), "", ["A", "", "B", "", "C"])).toBeNull();
    expect(followParagraph(null, "", ["a", "", "b"])).toBeNull();
    expect(followParagraph(null, "b", ["a", "b"])).toBeNull();
  });

  it("among paragraphs alike, one that came or went beside it may have been this one", () => {
    expect(followParagraph(was(["a", "b", "b", "c"], 1), "b", ["a", "b", "c"])).toBeNull();
    expect(followParagraph(was(["a", "b", "b", "c"], 2), "b", ["a", "b", "c"])).toBeNull();
    expect(followParagraph(was(["a", "b", "c"], 1), "b", ["a", "b", "b", "c"])).toBeNull();
    expect(followParagraph(was(["a", "b", "b", "c"], 1), "b", ["a", "b", "x", "y"])).toBeNull();
    expect(followParagraph(was(["t", "p", "b", "q", "b", "r"], 4), "b", ["t", "P", "b", "r"])).toBeNull();
    // Further away it does not matter.
    expect(followParagraph(was(["a", "b", "b", "c", "d"], 1), "b", ["a", "b", "b", "d"])).toBe(1);
    expect(followParagraph(was(["b", "x", "b", "y"], 2), "b", ["b", "x", "b"])).toBe(2);
  });

  it("a change that reads the same at several places tells nothing between them", () => {
    expect(followParagraph(was(["a", "b", "a", "b"], 1), "b", ["a", "b"])).toBeNull();
    expect(followParagraph(was(["a", "b"], 1), "b", ["a", "b", "a", "b"])).toBeNull();
  });
});
