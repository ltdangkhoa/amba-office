// Every ⌘Z / ⌘⇧Z is honoured in order (queued behind the writes on their way, never
// dropped), and "select, type" is one undo step.
import { describe, expect, it } from "vitest";
import type { DocxPageLayout } from "./types";
import { stepsHold, wordHistory } from "./wordHistory";
import { fakePlaced } from "./word.testkit";
import type { WordEditStep } from "./wordEditStep";

type Step = { id: string };

function setup(refuse: (s: Step, forward: boolean) => boolean = () => false) {
  const log: string[] = [];
  let saving: Promise<void> | null = null;
  let blocked = false;
  let line = {};
  const asked: string[] = [];
  let holds = false;
  const h = wordHistory<Step>({
    apply: async (s, forward) => {
      await new Promise((r) => setTimeout(r, 1));
      if (refuse(s, forward)) return false;
      log.push(`${forward ? "redo" : "undo"} ${s.id}`);
      return true;
    },
    settled: async () => {
      while (saving) await saving;
    },
    blocked: () => blocked,
    done: () => {},
    line: () => line,
    foreign: (steps, forward) => (asked.push(`${forward ? "redo" : "undo"} ${steps.map((s) => s.id).join("+")}`), holds),
    limit: 100,
  });
  const ids = (stack: typeof h.undoStack) => stack.value.map((e) => ("steps" in e ? e.steps.map((s) => s.id).join("+") : e.id));
  return {
    h,
    log,
    ids,
    save(ms: number) {
      saving = new Promise((r) => setTimeout(r, ms)).then(() => void (saving = null));
    },
    block: (b: boolean) => (blocked = b),
    asked,
    /** Somebody else writes the file; `may`: the steps hold all the same. */
    theirs(may = false) {
      line = {};
      holds = may;
    },
  };
}

describe("wordHistory", () => {
  it("five ⌘Z pressed at once, during a save, undo five steps in order once the save is done", async () => {
    const t = setup();
    for (const id of ["a", "b", "c", "d", "e", "f", "g"]) t.h.push({ id });
    t.save(20);
    const keys = [0, 1, 2, 3, 4].map(() => t.h.undo());
    expect(t.log).toEqual([]);
    await Promise.all(keys);
    expect(t.log).toEqual(["undo g", "undo f", "undo e", "undo d", "undo c"]);
    expect(t.ids(t.h.undoStack)).toEqual(["a", "b"]);
    expect(t.ids(t.h.redoStack)).toEqual(["g", "f", "e", "d", "c"]);
    await Promise.all([t.h.redo(), t.h.redo(), t.h.undo()]);
    expect(t.log.slice(5)).toEqual(["redo c", "redo d", "undo d"]);
  });

  it("a step pushed onto the top step joins it: one ⌘Z undoes both, last first; ⌘⇧Z redoes both", async () => {
    const t = setup();
    const range = { id: "range" };
    t.h.push({ id: "before" });
    t.h.push(range);
    t.h.push({ id: "text" }, range);
    expect(t.ids(t.h.undoStack)).toEqual(["before", "range+text"]);
    await t.h.undo();
    expect(t.log).toEqual(["undo text", "undo range"]);
    expect(t.ids(t.h.undoStack)).toEqual(["before"]);
    await t.h.redo();
    expect(t.log.slice(2)).toEqual(["redo range", "redo text"]);
    expect(t.ids(t.h.undoStack)).toEqual(["before", "range+text"]);
  });

  it("joins only while that step is still on top", () => {
    const t = setup();
    const range = { id: "range" };
    t.h.push(range);
    t.h.push({ id: "other" });
    t.h.push({ id: "text" }, range);
    expect(t.ids(t.h.undoStack)).toEqual(["range", "other", "text"]);
  });

  it("a group refused partway: the steps that went through move over, the rest stay", async () => {
    let refuseRange = true;
    const t = setup((s) => s.id === "range" && refuseRange);
    const range = { id: "range" };
    t.h.push(range);
    t.h.push({ id: "text" }, range);
    await t.h.undo();
    expect(t.ids(t.h.undoStack)).toEqual(["range"]);
    expect(t.ids(t.h.redoStack)).toEqual(["text"]);
    refuseRange = false;
    await t.h.undo();
    expect(t.log).toEqual(["undo text", "undo range"]);
    expect(t.ids(t.h.redoStack)).toEqual(["text", "range"]);
  });

  it("a read-only or busy file takes no ⌘Z; a cleared history (conflict) mid-write moves nothing", async () => {
    const t = setup();
    t.h.push({ id: "a" });
    t.block(true);
    await t.h.undo();
    expect(t.log).toEqual([]);
    t.block(false);
    const key = t.h.undo();
    setTimeout(() => t.h.clear(), 0);
    await key;
    expect(t.log).toEqual(["undo a"]);
    expect(t.ids(t.h.undoStack)).toEqual([]);
    expect(t.ids(t.h.redoStack)).toEqual([]);
  });

  it("somebody else wrote after an undo: its redo is asked first, and refused it stays", async () => {
    const t = setup();
    for (const id of ["a", "b", "c"]) t.h.push({ id });
    await t.h.undo();
    t.theirs(true);
    await t.h.undo();
    expect(t.asked).toEqual(["undo b"]);
    t.theirs(true);
    await t.h.undo();
    t.theirs();
    await t.h.redo();
    await t.h.redo();
    expect(t.log).toEqual(["undo c", "undo b", "undo a"]);
    expect([t.ids(t.h.undoStack), t.ids(t.h.redoStack)]).toEqual([[], ["c", "b", "a"]]);
    expect(t.asked.slice(2)).toEqual(["redo a", "redo a"]);
  });

  it("the last write being ours is not enough: the step undone before theirs is asked, the one after is not", async () => {
    const t = setup();
    for (const id of ["a", "b"]) t.h.push({ id });
    await t.h.undo();
    t.theirs(true);
    await t.h.undo();
    t.asked.length = 0;
    await t.h.redo();
    expect(t.asked).toEqual([]);
    await t.h.redo();
    expect(t.asked).toEqual(["redo b"]);
    expect(t.log).toEqual(["undo b", "undo a", "redo a", "redo b"]);
  });

  it("a group is asked for once, in the order it is to be written", async () => {
    const t = setup();
    const range = { id: "range" };
    t.h.push(range);
    t.h.push({ id: "text" }, range);
    t.theirs(true);
    await t.h.undo();
    t.theirs(true);
    await t.h.redo();
    expect(t.asked).toEqual(["undo text+range", "redo range+text"]);
  });
});

describe("stepsHold: a step on somebody else's version", () => {
  const pages = (texts: string[], more: Partial<DocxPageLayout> = {}) => ({ ...fakePlaced(texts.map((t, i) => ({ x: 72, y: 72 + 18 * i, w: 400, lines: [t] }))).layout, ...more });
  /** Paragraph `p` is in a cell that a merge covers: counted, but on no page. */
  const covered = (p: number) => {
    const l = pages(["a", "b", "c"]);
    return { ...l, fragments: l.fragments.filter((f) => f.paragraph !== p) };
  };
  const text = (paragraph: number, before: string, after: string): WordEditStep => ({ kind: "text", paragraph, before, after });
  const range = (from: number, fromText: string, to: number, toText: string): WordEditStep => ({ kind: "range", range: { from, fromText, fromOffset: 1, to, toText, toOffset: 1 }, merged: "x", revision: null });
  const row: WordEditStep = { kind: "table", edit: { kind: "deleteRows", table: 0, at: 1, count: 1 }, revisionId: "r" };
  const split: WordEditStep = { kind: "split", paragraph: 1, at: 1, first: "b", second: "c" };

  const cases: [string, DocxPageLayout | null, WordEditStep[], boolean, boolean][] = [
    ["its own text, the only one", pages(["a", "b", "c"]), [text(1, "b", "x")], true, true],
    ["the same, undone", pages(["a", "x", "c"]), [text(1, "b", "x")], false, true],
    ["a paragraph further on", pages(["new", "a", "b"]), [text(1, "b", "x")], true, false],
    ["an empty paragraph", pages(["a", "", "c"]), [text(1, "", "x")], true, false],
    ["emptied, undone", pages(["a", "", "c"]), [text(1, "b", "")], false, false],
    ["a second one like it", pages(["0", "0", "c"]), [text(1, "0", "x")], true, false],
    ["pages that are not the file's", null, [text(1, "b", "x")], true, false],
    ["only the first pages", pages(["a", "b", "c"], { partial: { estimate: 9 } }), [text(1, "b", "x")], true, false],
    ["more pages than are laid out", pages(["a", "b", "c"], { truncated: true }), [text(1, "b", "x")], true, false],
    ["another one that is drawn nowhere", covered(0), [text(1, "b", "x")], true, true],
    ["its own, drawn nowhere by now", covered(1), [text(1, "b", "x")], true, false],
    ["a row", pages(["a", "b", "c"]), [row], true, false],
    ["a row undone: the file compares it", pages(["a", "b", "c"]), [row], false, true],
    ["a selection over two paragraphs", pages(["a", "b", "c"]), [range(0, "a", 1, "b")], true, true],
    ["a selection over three: the middle one may be theirs", pages(["a", "HỌ", "c"]), [range(0, "a", 2, "c")], true, false],
    ["typed over a selection: the text is ours by then", pages(["a", "b", "x"]), [range(0, "a", 1, "b"), text(0, "x", "xy")], true, true],
    ["an Enter, then a letter in the new paragraph", pages(["a", "bc", "c"]), [split, text(2, "c", "cd")], true, true],
    ["both undone", pages(["a", "b", "cd"]), [text(2, "c", "cd"), split], false, true],
    ["joined with an empty one", pages(["a", "b", "", ""]), [{ kind: "merge", paragraph: 1, first: "b", second: "" }], true, false],
    ["a row and a text", pages(["a", "b", "c"]), [row, text(1, "b", "x")], false, false],
  ];
  for (const [what, l, steps, forward, holds] of cases) it(`${what}: ${holds ? "runs" : "refused"}`, () => expect(stepsHold(l, steps, forward)).toBe(holds));

  it("the same text in a header is another story; the step's own number counts within it", () => {
    const l = pages(["a", "b", "b", "h"], { paragraphCount: 2, storyBase: 2, stories: [0, 1].map((index) => ({ kind: "header" as const, part: "word/header1.xml", index, host: 0, ordinal: 0 })) });
    expect(stepsHold(l, [text(1, "b", "x")], true)).toBe(true);
    expect(stepsHold(l, [text(2, "b", "x")], true)).toBe(true);
    expect(stepsHold(l, [text(3, "b", "x")], true)).toBe(false);
  });
});
