// What is kept of typed text the file refused.
import { describe, expect, it } from "vitest";
import { owedParagraph, ownSide, worthKeeping } from "./typingHeld";
import type { JoinMark, Session, SplitMark } from "./typingSession";

const session = (x: Partial<Session>): Session => ({ paragraph: 1, saved: "", text: "", caret: 0, range: null, links: [], breaks: [], owned: true, ...x });
const split = (from: Session, part: string, x: Partial<SplitMark> = {}): SplitMark => ({ head: "", failed: false, links: [], breaks: [], from, part, ...x });
const join = (x: Partial<JoinMark>): JoinMark => ({ failed: false, a: "", b: "", dir: 1, ...x });

describe("owedParagraph", () => {
  const first = session({ saved: "abcd", text: "abXcd", caret: 3 });

  it("an Enter not written goes back into the paragraph it was pressed in", () => {
    const second = session({ paragraph: 2, saved: "cd", text: "Zcd", caret: 1, made: split(first, "abX") });
    const third = session({ paragraph: 3, saved: "cd", text: "Wcd", caret: 1, made: split(second, "Z") });
    expect(owedParagraph(third)).toMatchObject({ root: first, text: "abX\nZ\nWcd", caret: 7 });
  });

  it("an Enter the file has starts a paragraph of its own", () => {
    const second = session({ paragraph: 2, saved: "cd", text: "Zcd", caret: 1, made: split(first, "abX", { done: true }) });
    expect(owedParagraph(second)).toMatchObject({ root: second, text: "Zcd", caret: 1 });
  });

  it("an Enter taken back before it was written leaves the paragraph whole", () => {
    const second = session({ paragraph: 2, saved: "cd", text: "cd", made: split(first, "abX") });
    const whole = session({ saved: "abXcd", text: "abXYcd", caret: 4, joined: join({ from: second, a: "abX", b: "cd", dir: -1, unsplit: true }) });
    expect(owedParagraph(whole)).toMatchObject({ root: first, text: "abXYcd", caret: 4 });
  });

  it("text after a join not written stays with the side it was typed on; else it is only copied", () => {
    const joined = (text: string, caret: number) => session({ saved: "PREabcd", text, caret, joined: join({ from: first, a: "PRE", b: "abcd", dir: -1 }) });
    expect(owedParagraph(joined("PREZabcd", 4))).toMatchObject({ root: first, text: "Zabcd", caret: 1 });
    expect(owedParagraph(joined("PZREabcd", 2))).toMatchObject({ text: "PZREabcd", copy: true });
  });

  it("text over a removed selection that was not written is only copied", () => {
    const cut = session({ saved: "ad", text: "aXd", caret: 2, joined: join({}) });
    expect(owedParagraph(cut)).toMatchObject({ root: cut, text: "aXd", copy: true });
  });
});

it("ownSide reads the text after a forward Delete from its start", () => {
  expect(ownSide({ a: "ab", b: "cd", dir: 1 }, "abXcd", 3)).toEqual({ text: "abX", caret: 3 });
  expect(ownSide({ a: "ab", b: "cd", dir: 1 }, "abcXd", 4)).toBeNull();
});

it("worthKeeping: an Enter alone is no text; a refused text counts only what was typed", () => {
  expect(worthKeeping("abcd", "ab\ncd", "conflict")).toBe(false);
  expect(worthKeeping("abcd", "ab\nXcd", "refused")).toBe(true);
  expect(worthKeeping("abcd", "acd", "conflict")).toBe(true);
  expect(worthKeeping("abcd", "acd", "refused")).toBe(false);
});
