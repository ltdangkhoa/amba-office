// What a typed text changes: an insertion that several places would give stands where the caret is.
import { describe, expect, it } from "vitest";
import { caretPlaces, cellKey, changedSpan } from "./textChange";

describe("the change between two texts", () => {
  it("an insertion that would fit at several places is at the caret", () => {
    // " và" typed right after "đậm": without the caret it reads as "và " after the space.
    expect(changedSpan("Chữ đậm tiếp", "Chữ đậm và tiếp", 11)).toEqual({ from: 8, to: 11, oldTo: 8 });
    expect(changedSpan("Chữ đậm tiếp", "Chữ đậm và tiếp", 10)).toEqual({ from: 7, to: 10, oldTo: 7 });
    // Typing over a selection: the replaced part.
    expect(changedSpan("abcd", "aXd", 2)).toEqual({ from: 1, to: 2, oldTo: 3 });
  });

  it("the caret goes with a write only where it moves the insertion", () => {
    expect(caretPlaces("Chữ đậm tiếp", "Chữ đậm và tiếp", 10)).toBe(true);
    expect(caretPlaces("Chữ đậm tiếp", "Chữ đậm và tiếp", 11)).toBe(false);
    expect(caretPlaces("ab", "abc", 3)).toBe(false);
  });

  it("two parts stand in one cell where their cells have one corner", () => {
    const part = (cell?: [number, number]) => cellKey({ paragraph: 0, page: 0, rect: { x: 0, y: 0, w: 1, h: 1 }, start: 0, end: 0, text: "", ...(cell && { cell: { x: cell[0], y: cell[1], w: 9, h: 9 } }) });
    expect(part([72, 100])).toBe(part([72.2, 99.9]));
    expect(part([72, 100])).not.toBe(part([172, 100]));
    expect(part()).toBe("");
  });
});
