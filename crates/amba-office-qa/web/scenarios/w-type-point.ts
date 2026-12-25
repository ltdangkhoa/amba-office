/**
 * The pointer right after typing, while the page still has the lines before it: a click, a drag and a
 * shift click are where the user sees the text, in the paragraph typed in, in the one below it that the
 * new line moved down, and across a page end. The next letter tells where that was.
 *
 * The new pages are kept back (`withPagesHeld`) until the pointer is done, so every step acts on the old
 * lines whatever the machine's speed. Judged is the file on the disk, the caret, and that no text waits.
 */
import { byTestId, frames, sleep, waitFor } from "../dom";
import { closeAll, officeVerify, openFromTree, projectWith } from "../files";
import type { Harness, StepContext } from "../harness";
import type { QaFixture } from "../host";
import { withPagesHeld } from "../pagesHeld";
import type { Scenario } from "../scenario";
import { clickText, documentXml, paraIndex, paraText, placePoint, typeText, wordIdle, wordReady, wordView } from "../word";
import { parasOf, pasteClip, settled } from "../wordHunt";

export interface TypePointApp {
  /** The commands that lay a document out: their answers are kept back. */
  layoutCommands: readonly string[];
}

interface Point {
  page: number;
  x: number;
  y: number;
}

const P1 = "Đoạn một của bài kiểm tra.";
const P2 = "Đoạn hai nối vào đây.";
/** Typed behind the first paragraph: more than a line, `MARK` in the new one. */
const MARK = "mốc";
const ADDED = " Câu này được gõ thêm vào cuối đoạn cho đến khi dòng chữ dài quá bề ngang của trang giấy và phải xuống hàng, ở đó có chữ mốc để bấm.";
/** The word `MARK` begins `BEFORE` characters into the typed paragraph. */
const TYPED = P1 + ADDED;
const BEFORE = Array.from(TYPED.slice(0, TYPED.indexOf(MARK))).length;
const STEPS: Array<[id: string, short: string]> = [
  ["tp-1", "Type, click in the same paragraph, type"],
  ["tp-2", "Type, click in the paragraph below, type"],
  ["tp-3", "Type, drag from the new line, type"],
  ["tp-4", "Type, shift click, type"],
  ["tp-5", "Type at the end of a page, point at the next page, type"],
];

const nfc = (s: string) => s.normalize("NFC");
const cut = (s: string, from: number, to?: number) => Array.from(s).slice(from, to).join("");
const show = (paras: string[]) => paras.map((t) => t || "∅").join(" | ");
const file = (name: string) => `desk/${name}.docx`;
const docs = (id: string, ...names: string[]): QaFixture[] => names.map((n) => ["edit-docx", file(n), [id]]);
const bodyOf = async (abs: string) => parasOf(await documentXml(abs));
const caret = () => wordView().probe.caret();

async function open(path: string) {
  await closeAll();
  await openFromTree(path);
  await wordReady();
  await waitFor(() => !wordView().layout.value?.partial, "the whole document laid out", 20_000);
  await wordIdle();
}

async function caretAt(paragraph: number, offset: number) {
  await clickText(paragraph, offset);
  await waitFor(() => caret()?.paragraph === paragraph && caret()?.offset === offset, `the caret at ${paragraph}:${offset}`, 10_000);
  // Clicks in a row at one spot count as a double click: keep the next one apart.
  await sleep(550);
}

const pageOf = (p: Point) => wordView().el.querySelector<HTMLElement>(`.wpv-page[data-page="${p.page}"]`)!;
const pointer = (type: string, p: Point, more: PointerEventInit = {}) =>
  new PointerEvent(type, { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 0, buttons: 1, pointerId: 1, pointerType: "mouse", isPrimary: true, ...more });

function press(p: Point, shiftKey = false) {
  pageOf(p).dispatchEvent(pointer("pointerdown", p, { shiftKey }));
  window.dispatchEvent(pointer("pointerup", p, { shiftKey, buttons: 0 }));
}

async function drag(a: Point, b: Point) {
  pageOf(a).dispatchEvent(pointer("pointerdown", a));
  for (let i = 1; i <= 8; i++) {
    window.dispatchEvent(pointer("pointermove", { ...a, x: a.x + ((b.x - a.x) * i) / 8, y: a.y + ((b.y - a.y) * i) / 8 }));
    await frames(1);
  }
  window.dispatchEvent(pointer("pointerup", b, { buttons: 0 }));
}

/** The lines drawn for the typed text. */
const drawnLines = () => Array.from(wordView().el.querySelectorAll<SVGTextElement>('svg[data-patch="true"] text'));

/** The point right before `word` in the text as it is drawn while it is typed. */
async function drawnPoint(word: string): Promise<Point> {
  const line = await waitFor(() => drawnLines().find((l) => nfc(l.textContent ?? "").includes(word)) ?? null, `"${word}" drawn on the page`, 5000);
  const at = line.getStartPositionOfChar(nfc(line.textContent ?? "").indexOf(word));
  const p = new DOMPoint(at.x + 0.5, at.y - 3).matrixTransform(line.getScreenCTM()!);
  return { page: Number(line.closest<HTMLElement>(".wpv-page")!.dataset.page), x: p.x, y: p.y };
}

/** How far down what is below the typed paragraph is seen from where the old page has it. */
function movedDown(s: StepContext, linesBefore: number): number {
  const lines = drawnLines();
  s.must(lines.length > linesBefore, `the typed text takes a new line: ${linesBefore} before, ${lines.length} drawn`);
  const [a, b] = lines.map((l) => new DOMPoint(0, Number(l.getAttribute("y"))).matrixTransform(l.getScreenCTM()!).y);
  return (b - a) * (lines.length - linesBefore);
}

/** Waits until the body on the disk is `want`, and judges it, the caret, the bar and the file. */
async function ends(s: StepContext, what: string, abs: string, want: string[], text: string, offset: number) {
  const same = (now: string[]) => show(now) === show(want.map(nfc));
  await waitFor(async () => same(await bodyOf(abs)), "the letters in the file", 15_000).catch(() => null);
  await settled();
  const now = await bodyOf(abs);
  s.check(same(now), `${what}: the file: ${show(now)}`);
  const there = () => {
    const c = caret();
    return !!c && nfc(paraText(c.paragraph)) === nfc(text) && c.offset === offset;
  };
  await waitFor(there, "the caret behind the last letter", 10_000).catch(() => null);
  const c = caret();
  s.check(there(), `${what}: the caret is ${c ? `in "${paraText(c.paragraph)}" at ${c.offset}` : "nowhere"}, expected "${text}" at ${offset}`);
  s.check(!byTestId("word-held", wordView().el), `${what}: nothing is left to save`);
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `${what}: the Office verifier passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

export const wordTypePoint = (app: TypePointApp): Scenario => ({
  ref: "w-type-point",
  title: "The pointer right after typing is where the user sees the text",
  async run(h: Harness) {
    h.stepDeadlineMs = 120_000;
    const p = await projectWith(h, "Word type point QA", [
      ...docs("tp-1", "Bam cung doan"),
      ...docs("tp-2", "Bam doan duoi"),
      ...docs("tp-3", "Keo trong doan", "Keo xuong duoi"),
      ...docs("tp-4", "Shift cung doan", "Shift doan duoi"),
      ...docs("tp-5", "Bam trang sau", "Keo trang sau", "Shift trang sau"),
    ]);

    /** Types `ADDED` behind the first paragraph with the pages kept back, lets `act` point, then types Y. */
    async function typed(s: StepContext, name: string, act: (below: Point) => Promise<void>) {
      await open(file(name));
      const abs = p.abs(file(name));
      const before = await bodyOf(abs);
      const i = paraIndex(P1);
      const [a, b] = [await placePoint(i, 0), await placePoint(i, Array.from(P1).length)];
      s.must(Math.abs(a.y - b.y) < 2, "the first paragraph is one line");
      await caretAt(i, Array.from(P1).length);
      const below = await placePoint(paraIndex(P2), 4);
      await withPagesHeld(app.layoutCommands, async () => {
        await typeText(ADDED);
        await waitFor(() => drawnLines().length > 1, "the new line drawn", 5000);
        await act({ ...below, y: below.y + movedDown(s, 1) });
        await frames(1);
        await typeText("Y");
      });
      return { abs, before };
    }
    /** The body with the two first paragraphs replaced. */
    const withBoth = (before: string[], one: string[], two: string[]) => before.flatMap((t) => (t === nfc(P1) ? one : t === nfc(P2) ? two : [t]));

    await h.step(...STEPS[0], "Text is typed behind the first paragraph until it takes a new line. In the same moment a word of the new line is clicked and a letter typed: the letter is right before that word.", async (s) => {
      const { abs, before } = await typed(s, "Bam cung doan", async () => press(await drawnPoint(MARK)));
      const mine = `${cut(TYPED, 0, BEFORE)}Y${cut(TYPED, BEFORE)}`;
      await ends(s, "a click", abs, withBoth(before, [mine], [P2]), mine, BEFORE + 1);
      await s.shot("click");
    });

    await h.step(...STEPS[1], "The same text, then a click in the paragraph below, where it is seen a line further down: the letter is there, and the typed text is whole.", async (s) => {
      const { abs, before } = await typed(s, "Bam doan duoi", async (below) => press(below));
      const mine = `${cut(P2, 0, 4)}Y${cut(P2, 4)}`;
      await ends(s, "a click below", abs, withBoth(before, [TYPED], [mine]), mine, 5);
      await s.shot("below");
    });

    await h.step(...STEPS[2], "The same text, then a drag that starts at a word of the new line: once over that word, once into the paragraph below. The letter takes the place of what was dragged over and of nothing else.", async (s) => {
      const one = await typed(s, "Keo trong doan", async () => drag(await drawnPoint(MARK), await drawnPoint(" để bấm")));
      const mine = `${cut(TYPED, 0, BEFORE)}Y${cut(TYPED, BEFORE + Array.from(MARK).length)}`;
      await ends(s, "over a word", one.abs, withBoth(one.before, [mine], [P2]), mine, BEFORE + 1);
      await s.shot("word");
      const two = await typed(s, "Keo xuong duoi", async (below) => drag(await drawnPoint(MARK), below));
      const joined = `${cut(TYPED, 0, BEFORE)}Y${cut(P2, 4)}`;
      await ends(s, "into the paragraph below", two.abs, withBoth(two.before, [joined], []), joined, BEFORE + 1);
      await s.shot("down");
    });

    await h.step(...STEPS[3], "The same text, then a shift click: once at a word of the new line, once in the paragraph below. What is selected goes from the end of the typed text to the click, and the letter takes its place.", async (s) => {
      const one = await typed(s, "Shift cung doan", async () => press(await drawnPoint(MARK), true));
      const mine = `${cut(TYPED, 0, BEFORE)}Y`;
      await ends(s, "in the typed text", one.abs, withBoth(one.before, [mine], [P2]), mine, BEFORE + 1);
      await s.shot("same");
      const two = await typed(s, "Shift doan duoi", async (below) => press(below, true));
      const joined = `${TYPED}Y${cut(P2, 4)}`;
      await ends(s, "in the paragraph below", two.abs, withBoth(two.before, [joined], []), joined, Array.from(TYPED).length + 1);
      await s.shot("below");
    });

    await h.step(...STEPS[4], "In a document of two pages letters are typed in the last paragraph of the first page. In the same moment the first paragraph of the next page is clicked, dragged to from the typed letters, or shift clicked: the next letter is there, or takes the place of what was selected across the page end.", async (s) => {
      for (const [what, name] of [["a click", "Bam trang sau"], ["a drag", "Keo trang sau"], ["a shift click", "Shift trang sau"]]) {
        await open(file(name));
        const abs = p.abs(file(name));
        await caretAt(paraIndex(P2), Array.from(P2).length);
        await pasteClip(`\n${Array.from({ length: 70 }, (_, i) => `Hàng số ${i + 100}`).join("\n")}`);
        await waitFor(async () => (await bodyOf(abs)).includes(nfc("Hàng số 169")), "the pasted lines in the file", 15_000);
        await settled();
        const before = await bodyOf(abs);
        const frags = wordView().layout.value!.fragments.filter((f) => nfc(f.text).startsWith(nfc("Hàng số")));
        const next = frags.find((f) => f.page === 1);
        const last = frags.filter((f) => f.page === 0).pop();
        s.must(!!next && !!last && next.paragraph === last.paragraph + 1, "the pasted lines go on on the second page");
        const [l, n] = [nfc(last!.text), nfc(next!.text)];
        const scroller = wordView().el.querySelector<HTMLElement>('[data-testid="word-pages-body"]')!;
        scroller.scrollTop = wordView().tops.value[1] - scroller.clientHeight / 2;
        await frames(2);
        await caretAt(last!.paragraph, Array.from(l).length);
        const there = await placePoint(next!.paragraph, 4);
        await withPagesHeld(app.layoutCommands, async () => {
          await typeText(` ${MARK}`);
          if (what === "a click") press(there);
          else if (what === "a drag") await drag(await drawnPoint(MARK), there);
          else press(there, true);
          await frames(1);
          await typeText("Y");
        });
        const grown = `${l} ${MARK}`;
        const click = `${cut(n, 0, 4)}Y${cut(n, 4)}`;
        const from = what === "a drag" ? `${l} ` : grown;
        const joined = `${from}Y${cut(n, 4)}`;
        const want = before.flatMap((t) => (t === l ? (what === "a click" ? [grown] : [joined]) : t === n ? (what === "a click" ? [click] : []) : [t]));
        await ends(s, what, abs, want, what === "a click" ? click : joined, what === "a click" ? 5 : Array.from(from).length + 1);
        await s.shot(what.replace(/^a /, "").replace(" ", "-"));
      }
    });
  },
});
