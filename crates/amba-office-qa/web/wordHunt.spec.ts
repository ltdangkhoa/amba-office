import { describe, expect, it } from "vitest";
import { judgeCaret, WAITS, type Pt, type Wait } from "./wordHunt";

const at = (x: number, y = 50, page = 0): Pt => ({ page, x, y });

describe("the caret a hunt judges", () => {
  it("passes a caret drawn where the new pages have it", () => {
    expect(judgeCaret({ pre: at(10), opt: at(20), truth: at(21), drawn: true })).toEqual({ red: null, waited: null });
  });

  it("is red for a wait without a reason, with or without a caret on the page", () => {
    expect(judgeCaret({ pre: at(10), opt: at(10), truth: at(40), drawn: false }).red).toMatch(/waited.*no reason.*x 30\.0/);
    expect(judgeCaret({ pre: null, opt: null, truth: at(40), drawn: false }).red).toMatch(/waited.*no caret drawn/);
  });

  it("lets a named wait pass, and says which", () => {
    for (const w of Object.keys(WAITS) as Wait[]) expect(judgeCaret({ pre: at(10), opt: at(10), truth: at(40), drawn: false }, w)).toEqual({ red: null, waited: w });
  });

  it("judges a named action that did not wait like any other", () => {
    expect(judgeCaret({ pre: at(10), opt: at(20), truth: at(40), drawn: false }, "enter").red).toMatch(/^optimistic caret off/);
    expect(judgeCaret({ pre: at(10), opt: at(10), truth: at(40), drawn: true }, "enter").red).toMatch(/^optimistic caret off/);
    expect(judgeCaret({ pre: at(10), opt: null, truth: at(40), drawn: true }, "enter").red).toBe("no caret drawn before the new pages");
  });

  it("lets text at the page's edge be drawn without a caret, not with a wrong one", () => {
    expect(judgeCaret({ pre: at(10), opt: null, truth: at(40), drawn: true }, "edge")).toEqual({ red: null, waited: "edge" });
    expect(judgeCaret({ pre: at(10), opt: at(20), truth: at(40), drawn: true }, "edge").red).toMatch(/^optimistic caret off/);
  });

  it("does not let a wrong caret stand at the page's edge for a moment, nor wait for ever", () => {
    const none = { pre: at(10), opt: null, truth: at(40), drawn: true };
    expect(judgeCaret({ ...none, seen: [at(10), at(20)], back: 400 }, "edge").red).toMatch(/^a caret at a wrong place/);
    expect(judgeCaret({ ...none, seen: [at(10), at(40)], back: 400 }, "edge")).toEqual({ red: null, waited: "edge" });
    expect(judgeCaret({ ...none, seen: [], back: null }, "edge").red).toMatch(/^no caret for/);
  });

  it("has no wait to judge where the caret stays or a selection stands", () => {
    expect(judgeCaret({ pre: at(10), opt: at(10), truth: at(10), drawn: false }).red).toBeNull();
    expect(judgeCaret({ pre: at(10), opt: at(10), truth: null, drawn: false }).red).toBeNull();
  });
});
