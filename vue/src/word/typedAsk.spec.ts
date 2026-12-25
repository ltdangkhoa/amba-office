// Which paragraphs of the file a typed text stands for, while keys that make, join or remove paragraphs are not
// written yet; and offsets in the text as the layout counts them.
import { describe, expect, it } from "vitest";
import { restingQuestion, typedQuestion, withComposition } from "./typedAsk";
import { cpLength } from "./typingModel";
import type { TypedFormat } from "./typingOptions";
import type { JoinMark, PendingSplit, Session, Shown } from "./typingSession";
import { fakePlaced } from "./word.testkit";

const { layout } = fakePlaced(["zero", "one", "two", "three"].map((t, i) => ({ x: 72, y: 72 + 18 * i, w: 200, lines: [t] })));
const session = (paragraph: number, saved: string, more: Partial<Session> = {}): Session => ({ paragraph, saved, text: saved, caret: 0, range: null, links: [], breaks: [], owned: true, ...more });
const shown = (s: Session, before: string[] = []): Shown => ({ paragraph: s.paragraph - before.length, texts: [...before, s.text], text: "", caret: 0, absorb: 0 });
const ask = (s: Session, before?: string[], composition = "", waiting: TypedFormat | null = null) => typedQuestion(layout, s, shown(s, before), composition, waiting, 0)?.ask;
/** The session Enter makes of `s` at its caret. */
function enter(s: Session, done = false): Session {
  const all = Array.from(s.text);
  const [part, text] = [all.slice(0, s.caret).join(""), all.slice(s.caret).join("")];
  const origin: PendingSplit = s.origin ?? { paragraph: s.paragraph, head: "", waiting: 1 };
  return session(s.paragraph + 1, text, { origin, made: { head: s.made ? "…" : "", failed: false, done, from: s, part, prev: s.made, links: [], breaks: [] } });
}
/** The session Backspace makes of `s` below a paragraph of text `a`, or Delete above one of text `b`. */
const join = (s: Session, a: string, b: string, dir: 1 | -1, more: Partial<JoinMark> = {}) => session(dir > 0 ? s.paragraph : s.paragraph - 1, a + b, { joined: { failed: false, from: s, a, b, dir, ...more } });

describe("the paragraphs asked about", () => {
  it("a paragraph typed in: what the file has of it, and its text", () => {
    const s = session(1, "one", { text: "onex", caret: 4 });
    expect(ask(s)).toEqual({ first: 1, count: 1, expected: ["one"], texts: ["onex"], caret: { text: 0, offset: 4 }, breaks: [] });
  });

  it("Enter not written yet: one paragraph of the file, two texts", () => {
    const s = enter(session(1, "one", { caret: 1 }));
    expect(ask(s, ["o"])).toMatchObject({ first: 1, count: 1, expected: ["one"], texts: ["o", "ne"], caret: { text: 1, offset: 0 } });
    const again = enter({ ...s, caret: 1 });
    expect(ask(again, ["o", "n"])).toMatchObject({ first: 1, count: 1, expected: ["one"], texts: ["o", "n", "e"] });
  });

  it("Enter written, its pages not shown: two of the file; a second one on its way counts with the paragraph it was pressed in", () => {
    const s = enter(session(1, "one", { caret: 1 }), true);
    s.text = "nex";
    expect(ask(s, ["o"])).toMatchObject({ first: 1, count: 2, expected: ["o", "ne"], texts: ["o", "nex"] });
    const again = enter({ ...s, caret: 1 });
    expect(ask(again, ["o", "n"])).toMatchObject({ first: 1, count: 2, expected: ["o", "ne"], texts: ["o", "n", "ex"] });
  });

  it("a refused Enter will never have a paragraph: nothing is asked", () => {
    const s = enter(session(1, "one", { caret: 1 }));
    s.made!.failed = true;
    expect(ask(s, ["o"])).toBeUndefined();
  });

  it("Backspace and Delete not written yet take in the paragraph above or below", () => {
    expect(ask(join(session(2, "two"), "one", "two", -1))).toMatchObject({ first: 1, count: 2, expected: ["one", "two"], texts: ["onetwo"] });
    expect(ask(join(session(1, "one"), "one", "two", 1))).toMatchObject({ first: 1, count: 2, expected: ["one", "two"] });
    // Two after each other.
    const two = join(session(3, "three"), "two", "three", -1);
    expect(ask(join(two, "one", "twothree", -1))).toMatchObject({ first: 1, count: 3, expected: ["one", "two", "three"] });
  });

  it("a written join is one paragraph; a refused one is not asked about", () => {
    const s = join(session(2, "two"), "one", "two", -1);
    s.joined!.done = true;
    expect(ask(s)).toMatchObject({ first: 1, count: 1, expected: ["onetwo"] });
    s.joined!.done = false;
    s.joined!.failed = true;
    expect(ask(s)).toBeUndefined();
  });

  it("Backspace that takes an Enter back asks as if neither was pressed", () => {
    const from = session(1, "one", { caret: 1 });
    expect(ask(join(enter(from), "o", "ne", -1, { unsplit: true }))).toMatchObject({ first: 1, count: 1, expected: ["one"], texts: ["one"] });
    expect(ask(join(enter(from, true), "o", "ne", -1, { unsplit: true }))).toMatchObject({ first: 1, count: 2, expected: ["o", "ne"], texts: ["one"] });
  });

  it("a removed selection: how many paragraphs, and what the first and the last say", () => {
    const s = session(0, "zeee", { joined: { failed: false, a: "", b: "", dir: 1, removed: { count: 4, ends: ["ze\u0301ro", "three"], from: 3 } } });
    expect(ask(s)).toMatchObject({ first: 0, count: 4, expected: ["ze\u0301ro", "three"], texts: ["zeee"], cut: 2 });
  });

  it("breaks that go: one being removed, and the paragraph that held only one", () => {
    expect(ask(session(1, "one two", { text: "Xone two", going: [{ at: 4 }] }))!.breaks).toEqual([{ paragraph: 0, offset: 3 }]);
    expect(ask(join(session(2, "two"), "", "two", -1, { drop: "other" }))!.breaks).toEqual([{ paragraph: 0, offset: 0, drop: true }]);
    expect(ask(join(session(2, ""), "one", "", -1, { drop: "own" }))!.breaks).toEqual([{ paragraph: 1, offset: 0, drop: true }]);
    expect(ask(join(session(1, "one"), "one", "", 1, { drop: "other" }))!.breaks).toEqual([{ paragraph: 1, offset: 0, drop: true }]);
  });
});

describe("offsets in the question", () => {
  it("count composed letters, and what is still composed stands at the caret", () => {
    const s = session(1, "one", { text: "Tie\u0302\u0301ng", caret: 5 });
    expect(cpLength(s.text)).toBe(7);
    const waiting = { paragraph: 1, at: 2, len: 3, change: { bold: true } } as unknown as TypedFormat;
    const q = ask(s, [], "vi", waiting)!;
    expect(q.texts).toEqual(["Tie\u0302\u0301ving"]);
    expect(q.caret).toEqual({ text: 0, offset: 5 });
    expect(q.composing).toEqual({ text: 0, start: 3, end: 5 });
    expect(q.format).toEqual({ range: { text: 0, start: 2, end: 3 }, change: { bold: true } });
  });

  it("the composition goes in at the caret", () => {
    expect(withComposition("a👍b", 2, "x")).toBe("a👍xb");
    expect(withComposition("ab", 1, "")).toBe("ab");
  });

  it("a caret at rest asks for its paragraph as it is", () => {
    expect(restingQuestion(layout, 2, "two", 1, 0)).toEqual({ ask: { first: 2, count: 1, expected: ["two"], texts: ["two"], caret: { text: 0, offset: 1 }, breaks: [] }, target: undefined });
  });
});
