/**
 * The caret as a person sees it after Enter, Backspace, Tab and Shift+Tab in list items
 * and tabs in plain paragraphs, on `word-tabs-docx` (default stops, custom left/centre/right/
 * decimal stops, a hanging-indent numbered list on levels 0–2, bullets) and `word-lists-docx`.
 *
 * Every row records two carets of the painted page: the optimistic one (the last bar drawn
 * before the new layout lands) and the truth (the bar on the relaid page, run with
 * `--verify-layout`), and checks the truth against Word's rule where one applies: after a list
 * label the caret stands at the text indent (`w:ind left`), after a tab at the stop it reached.
 * A row is red when the two carets are more than 2 pt apart or the truth breaks the rule.
 */
import { frames, sleep, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import type { Harness, StepContext } from "../harness";
import { clickText, layoutVersion, paraIndex, paraText, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const TFILE = "desk/Tab va thut le.docx";
const LFILE = "desk/Cac danh sach.docx";
/** Indent step of both fixtures' lists and the default tab stop, points. */
const STEP = 36;
const TOL = 2;

interface Pt {
  page: number;
  x: number;
  y: number;
}
interface Row {
  id: string;
  action: string;
  opt: Pt | null;
  truth: Pt | null;
  rule: number | null;
  red: string[];
}

/** The caret bar drawn on the page, in page points (null when none is drawn). */
function caretPt(): Pt | null {
  const el = wordView().el.querySelector<HTMLElement>('[data-caret="true"]');
  const page = el?.closest<HTMLElement>(".wpv-page");
  if (!el || !page) return null;
  const s = wordView().scale.value;
  return { page: Number(page.dataset.page ?? 0), x: parseFloat(el.style.left) / s, y: parseFloat(el.style.top) / s };
}

/** Waits until what was typed is written and laid out (no typing patch left). */
async function settled() {
  await wordIdle();
  await waitFor(() => !wordView().el.querySelector('svg[data-patch="true"]'), "the typed text laid out", 10_000).catch(() => null);
  await sleep(250);
}

/** Left of paragraph `i`'s box (its column) on the page, points. */
function boxX(i: number): number {
  const v = wordView();
  for (let p = 0; p < (v.layout.value?.pages.length ?? 0); p++) {
    const f = v.fragmentsOf(p).find((g) => g.paragraph === i);
    if (f) return f.rect.x;
  }
  return NaN;
}

/** The characters of paragraph `i`'s first line. */
function textGlyphs(i: number) {
  const v = wordView();
  for (let p = 0; p < (v.layout.value?.pages.length ?? 0); p++) {
    const first = v.probe.lines(p)?.find((l) => l.paragraph === i);
    if (first) return first.chars;
  }
  return [];
}

/** The x of the first tab stop right of `x` on the default stops of paragraph `i`. */
const nextStop = (i: number, x: number) => boxX(i) + STEP * Math.floor((x - boxX(i)) / STEP + 1 + 1e-3);

type Act = (() => Promise<void>) & { ahead?: boolean };

/**
 * Runs `act` and measures the caret: the last bar drawn while the layout is still the old one
 * (at most `wait` ms), then the bar once the edit is written and laid out. `rule` gives the x
 * Word puts the caret at, read on the relaid page (none: only the two carets); a rule that cannot be
 * read there is red, not left out. `act.ahead`: the page has to draw the change before the layout.
 */
async function measure(h: Harness, rows: Row[], id: string, action: string, act: Act, rule?: () => number | null, wait = 700) {
  await h.step(id, action, `${action}: the optimistic caret matches the relaid one within ${TOL} pt, and Word's caret rule holds.`, async (s: StepContext) => {
    const v0 = layoutVersion();
    const pre = caretPt();
    await act();
    let opt = caretPt();
    let drawn = false;
    const t0 = performance.now();
    while (performance.now() - t0 < wait && layoutVersion() === v0) {
      opt = caretPt() ?? opt;
      drawn ||= !!wordView().el.querySelector('svg[data-patch="true"]');
      await frames(1);
    }
    await settled();
    const truth = caretPt();
    const want = rule ? (rule() ?? NaN) : null;
    const red: string[] = [];
    // An action the page does not draw ahead (undo, a level change) leaves text and caret as
    // they were until the file's layout lands: nothing out of place, so no optimistic caret.
    const waits = !drawn && !!pre && !!opt && pre.page === opt.page && Math.abs(pre.x - opt.x) < 0.5 && Math.abs(pre.y - opt.y) < 0.5;
    if (waits) s.note("waits for the file: text and caret change together");
    if (!opt || !truth) red.push(opt ? "no caret after layout" : "no caret before layout");
    else if (!waits) {
      const dx = Math.abs(opt.x - truth.x);
      const dy = Math.abs(opt.y - truth.y);
      if (opt.page !== truth.page || dx > TOL || dy > TOL) red.push(`optimistic off by x ${dx.toFixed(1)} y ${dy.toFixed(1)} pt`);
    }
    if (act.ahead && !drawn) red.push("not drawn before the layout");
    if (Number.isNaN(want)) red.push("the page does not have the text the rule is read from");
    if (truth && want !== null && Math.abs(truth.x - want) > TOL) red.push(`truth x ${truth.x.toFixed(1)}, Word ${want.toFixed(1)}`);
    rows.push({ id, action, opt, truth, rule: want, red });
    if (red.length) s.note(`paragraphs: ${Array.from({ length: 12 }, (_, i) => JSON.stringify(paraText(i))).join(" ")}`);
    const f = (p: Pt | null) => (p ? `${p.x.toFixed(1)},${p.y.toFixed(1)}` : "none");
    s.check(!red.length, `opt ${f(opt)} truth ${f(truth)} rule ${want === null ? "–" : want.toFixed(1)}${red.length ? `: ${red.join("; ")}` : ""}`);
  });
}

/** The caret right now, as a rule (the place an undo must give back). */
const here = () => caretPt()?.x ?? NaN;
const undo = () => wordKey("z", { meta: true });
const key = (k: string, shift = false) => () => wordKey(k, { shift });
/** Letters are drawn at once, whatever the layout does. */
const type = (t: string): Act => Object.assign(() => typeText(t), { ahead: true });
const at = (text: string, off: number) => clickText(paraIndex(text), off);
const endOf = (text: string) => at(text, Array.from(text).length);
/** The text indent of a list item at `level` (both fixtures: `w:ind left` = 36 pt × (level + 1)). */
const indent = (i: () => number, level: number) => () => boxX(i()) + STEP * (level + 1);
/** Caret right after the typed text, which starts at the text indent `x0`. */
const afterText = (i: () => number, x0: () => number) => () => {
  const g = textGlyphs(i());
  return g.length ? x0() + g[g.length - 1].x1 - g[0].x0 : null;
};

async function lists(h: Harness, rows: Row[]) {
  const ok = await h.step("wlt-0", "Open the tabs file", "word-tabs-docx opens laid out.", async () => {
    await projectWith(h, "Word List Tab Eval", [["word-tabs-docx", TFILE], ["word-lists-docx", LFILE]]);
    await openFromTree(TFILE);
    await wordReady();
  });
  if (!ok) return;
  const one = "Mục số một";
  const two = "Mục số hai";
  const sub = "Mục con một";
  const next = (t: string) => () => paraIndex(t) + 1;

  // Enter at the end of an item, typing in the new one, two undos.
  await endOf(one);
  let back = here();
  await measure(h, rows, "wlt-1", "Enter at the end of a level-0 item", key("Enter"), indent(next(one), 0));
  await measure(h, rows, "wlt-2", "Type after Enter", type("Mới"), afterText(next(one), indent(next(one), 0)));
  await measure(h, rows, "wlt-3", "⌘Z the typing", undo, indent(next(one), 0));
  await measure(h, rows, "wlt-4", "⌘Z the Enter", undo, () => back);

  // Enter in the middle and at the start of an item.
  await at(two, 4);
  back = here();
  await measure(h, rows, "wlt-5", "Enter in the middle of an item", key("Enter"), indent(() => paraIndex("số hai"), 0));
  await measure(h, rows, "wlt-6", "⌘Z the middle Enter", undo, () => back);
  await at(sub, 0);
  back = here();
  await measure(h, rows, "wlt-7", "Enter at the start of a level-1 item", key("Enter"), indent(() => paraIndex(sub), 1));
  await measure(h, rows, "wlt-8", "⌘Z the start Enter", undo, () => back);

  // Enter on an empty item leaves the list; Backspace at an item's start takes its label off.
  await endOf(two);
  back = here();
  await measure(h, rows, "wlt-9", "Enter at the end of the last item", key("Enter"), indent(next(two), 0));
  await measure(h, rows, "wlt-10", "Enter on the empty item (leaves the list)", key("Enter"), () => boxX(paraIndex(two) + 1));
  await measure(h, rows, "wlt-11", "⌘Z leaving the list", undo, indent(next(two), 0));
  await measure(h, rows, "wlt-12", "⌘Z the Enter", undo, () => back);
  await at(two, 0);
  back = here();
  await measure(h, rows, "wlt-13", "Backspace at an item's start", key("Backspace"), () => textGlyphs(paraIndex(two))[0]?.x0 ?? null);
  await measure(h, rows, "wlt-14", "⌘Z the Backspace", undo, () => back);

  // Tab and Shift+Tab at an item's start change its level: label, indent and caret move together.
  await at(two, 0);
  await measure(h, rows, "wlt-15", "Tab at an item's start (level 0 → 1)", key("Tab"), indent(() => paraIndex(two), 1));
  await measure(h, rows, "wlt-16", "Shift+Tab at the item's start (level 1 → 0)", key("Tab", true), indent(() => paraIndex(two), 0));
  await at(sub, 0);
  await measure(h, rows, "wlt-17", "Tab at a level-1 item's start (1 → 2)", key("Tab"), indent(() => paraIndex(sub), 2));
  await measure(h, rows, "wlt-18", "⌘Z the level change", undo, indent(() => paraIndex(sub), 1));

  // Tab inside an item inserts a tab: the text after it snaps to the next stop.
  await at(one, 4);
  const before = here();
  await measure(h, rows, "wlt-19", "Tab in the middle of an item", key("Tab"), () => nextStop(paraIndex("Mục"), before));
  await measure(h, rows, "wlt-20", "⌘Z the tab", undo, () => before);
}

async function tabs(h: Harness, rows: Row[]) {
  const plain = "Đoạn thường để gõ tab";
  const plainAt = paraIndex(plain);
  const pi = () => plainAt;
  await at(plain, 0);
  const start = here();
  await measure(h, rows, "wlt-21", "Tab at a paragraph's start", key("Tab"), () => nextStop(pi(), start));
  await measure(h, rows, "wlt-22", "Type after the tab", type("X"), () => {
    const x = textGlyphs(pi()).find((c) => c.ch === "X");
    return x ? nextStop(pi(), start) + x.x1 - x.x0 : null;
  });
  await measure(h, rows, "wlt-23", "⌘Z the typing", undo, () => nextStop(pi(), start));
  await measure(h, rows, "wlt-24", "⌘Z the tab", undo, () => start);
  await at(plain, 5);
  const mid = here();
  await measure(h, rows, "wlt-25", "Tab in the middle of a paragraph", key("Tab"), () => nextStop(pi(), mid));
  await measure(h, rows, "wlt-26", "⌘Z the middle tab", undo, () => mid);
  await endOf(plain);
  const end = here();
  await measure(h, rows, "wlt-27", "Tab at a paragraph's end", key("Tab"), () => nextStop(pi(), end));
  await measure(h, rows, "wlt-28", "Type after the end tab", type("Y"), () => {
    const g = textGlyphs(pi());
    return g.length ? nextStop(pi(), end) + g[g.length - 1].x1 - g[g.length - 1].x0 : null;
  });
  await measure(h, rows, "wlt-29", "⌘Z the end typing", undo, () => nextStop(pi(), end));
  await measure(h, rows, "wlt-30", "⌘Z the end tab", undo, () => end);

  // Custom stops: a centre stop at 3", a right stop at 6", a decimal stop at 5.75".
  const col = () => paraIndex("Cột");
  const word = (w: string) => textGlyphs(col()).filter((c) => w.includes(c.ch));
  await endOf("Cột");
  const colEnd = here();
  await measure(h, rows, "wlt-31", "Tab to a centre stop", key("Tab"), () => boxX(col()) + 216);
  await measure(h, rows, "wlt-32", "Type at the centre stop", type("Giữa"), () => {
    const g = word("Giữa");
    return g.length ? boxX(col()) + 216 + (g[g.length - 1].x1 - g[0].x0) / 2 : null;
  });
  await measure(h, rows, "wlt-33", "Tab to a right stop", key("Tab"), () => boxX(col()) + 432);
  await measure(h, rows, "wlt-34", "Type at the right stop", type("Phải"), () => boxX(col()) + 432);
  await measure(h, rows, "wlt-35", "⌘Z the right-stop typing", undo, () => boxX(col()) + 432);
  await measure(h, rows, "wlt-36", "⌘Z the right tab", undo, () => {
    const g = word("Giữa");
    return g.length ? boxX(col()) + 216 + (g[g.length - 1].x1 - g[0].x0) / 2 : null;
  });
  await measure(h, rows, "wlt-37", "⌘Z the centre-stop typing", undo, () => boxX(col()) + 216);
  await measure(h, rows, "wlt-38", "⌘Z the centre tab", undo, () => colEnd);
  const stops = "A\tTrái\tGiữa\tPhải\t12.50";
  await endOf(stops);
  await measure(h, rows, "wlt-39", "Type at the decimal stop", type("5"), () => {
    const g = textGlyphs(paraIndex(stops));
    const dot = g.find((c, k) => c.ch === "." && k > g.length - 6);
    return dot ? boxX(paraIndex(stops)) + 414 + g[g.length - 1].x1 - dot.x0 : null;
  });
  await measure(h, rows, "wlt-40", "⌘Z the decimal typing", undo);
}

/** Enter in bullet and styled items of `word-lists-docx`. */
async function bullets(h: Harness, rows: Row[]) {
  const ok = await h.step("wlt-41", "Open the lists file", "word-lists-docx opens laid out.", async () => {
    await openFromTree(LFILE);
    await wordReady();
  });
  if (!ok) return;
  const b2 = "Mục chấm cấp hai";
  const st = "Kiểu một";
  await endOf(b2);
  await measure(h, rows, "wlt-42", "Enter at the end of a level-1 bullet", key("Enter"), indent(() => paraIndex(b2) + 1, 1));
  await measure(h, rows, "wlt-43", "Type after Enter in a bullet", type("Mới"), afterText(() => paraIndex(b2) + 1, indent(() => paraIndex(b2) + 1, 1)));
  await measure(h, rows, "wlt-44", "⌘Z the typing", undo, indent(() => paraIndex(b2) + 1, 1));
  await measure(h, rows, "wlt-45", "⌘Z the Enter", undo);
  await endOf(st);
  await measure(h, rows, "wlt-46", "Enter at the end of a styled numbered item", key("Enter"), indent(() => paraIndex(st) + 1, 0));
  await measure(h, rows, "wlt-47", "⌘Z the styled Enter", undo);
}

const scenario: Scenario = {
  ref: "w-list-tab-eval",
  title: "Word list and tab caret eval",
  async run(h: Harness) {
    const rows: Row[] = [];
    await lists(h, rows);
    await tabs(h, rows);
    await bullets(h, rows);
    h.metrics = { red: rows.filter((r) => r.red.length).length, rows: rows.map((r) => ({ id: r.id, action: r.action, opt: r.opt, truth: r.truth, rule: r.rule, red: r.red })) };
  },
};

export default scenario;
