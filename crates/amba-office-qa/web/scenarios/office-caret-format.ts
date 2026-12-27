/**
 * Caret-only formatting, as Word and PowerPoint do it, in
 * both editors on the synthetic files (`edit-docx`, `deck-pptx`):
 *
 * - a caret inside a word + ⌘B formats that word only;
 * - a caret at a word's edge + ⌘B writes nothing yet; the next typed text ("abc") gets the
 *   format and the word before it does not;
 * - the caret moved away, then typing: the text is not formatted.
 *
 * Every step is a person's (clicks, keys and typing on the hidden input) and the result is read
 * from the file on disk (`word/document.xml` runs, `ppt/slides/slide1.xml` runs) with the Office
 * verifier after every write. Slides first (steps ocf-s*), then Word (ocf-w*).
 */
import { frames, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import type { Harness, StepContext } from "../harness";
import { hostCan } from "../host";
import { inView, isOn, stripShows, viewer } from "../slides";
import { bodyParas, clickText, documentXml, fileShows, paraIndex, runs, typeText, wordIdle, wordKey, wordReady, wordView, type BodyPara } from "../word";
import type { Scenario } from "../scenario";

const DECK = "desk/Deck.pptx";
const DOC = "desk/Caret.docx";
const SLIDE_PART = "ppt/slides/slide1.xml";
/** The title as typed on the slide, and as it reads after the steps. */
const TITLE = "alpha beta";
const P2 = "Đoạn hai nối vào đây.";

interface Line {
  shape: string;
  slide: number;
  shapePara: number | null;
  text: string;
  rect: { x: number; y: number; w: number; h: number };
}
interface SlideLayout {
  width: number;
  texts: Line[];
}

/** Runs of the first paragraph of the slide part whose text matches: (rPr attributes, text). */
function slideRuns(xml: string, paraText: (t: string) => boolean): Array<{ rpr: string; text: string }> {
  for (const m of xml.matchAll(/<a:p>(.*?)<\/a:p>/gs)) {
    const rs = Array.from(m[1].matchAll(/<a:r>(.*?)<\/a:r>/gs)).map((r) => ({ rpr: r[1].match(/<a:rPr[^>]*>/)?.[0] ?? "", text: r[1].match(/<a:t>([^<]*)<\/a:t>/)?.[1] ?? "" }));
    if (rs.length && paraText(rs.map((r) => r.text).join(""))) return rs;
  }
  return [];
}
const hasB = (rpr: string) => /\bb="/.test(rpr);

const scenario: Scenario = {
  ref: "office-caret-format",
  title: "Caret-only formatting in Word and slides",
  async run(h: Harness) {
    // ─── Slides ───
    let abs = "";
    let absOf: (rel: string) => string = () => "";
    let pid = "";
    let current: Uint8Array = new Uint8Array();

    const textarea = () => viewer()?.querySelector<HTMLTextAreaElement>('[data-testid="slide-typing-input"]') ?? null;
    const control = (id: string) => inView(`fb-${id}`);
    const pressed = (id: string) => control(id)?.getAttribute("aria-pressed") === "true";
    const titleRuns = async () => slideRuns((await zipPart(abs, SLIDE_PART)) ?? "", (t) => t.includes("alpha") || t.includes("beta"));
    const shape = (rpr: string) => rpr.match(/\b(b|i)="\d"/g)?.join(" ") ?? "";

    async function verify(s: StepContext, file: string, after: string) {
      const v = await officeVerify(file);
      s.check(!v.problems.length, `the file passes the Office verifier after ${after}${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    }

    function pointer(type: string, x: number, y: number, target: Element) {
      const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") ? 1 : 0, pointerId: 1, pointerType: "mouse", isPrimary: true };
      target.dispatchEvent(new (type.startsWith("pointer") ? PointerEvent : MouseEvent)(type, init));
    }
    async function doubleClickTitle() {
      const l = await (hostCan("slideLayout")({ projectId: pid, path: DECK }, "vi") as Promise<SlideLayout>);
      const line = l.texts.find((x) => x.slide === 0 && x.shapePara === 0);
      const main = viewer()?.querySelector<HTMLElement>('[data-testid="slides-main"]');
      if (!line || !main) throw new Error("no title or no slide on screen");
      const r = main.getBoundingClientRect();
      const k = r.width / l.width;
      const x = r.left + (line.rect.x + Math.min(line.rect.w / 4, 40)) * k;
      const y = r.top + (line.rect.y + line.rect.h / 2) * k;
      await sleep(600);
      for (let i = 0; i < 2; i++) {
        pointer("pointerdown", x, y, main);
        pointer("mousedown", x, y, main);
        pointer("pointerup", x, y, window as unknown as Element);
        pointer("mouseup", x, y, main);
        pointer("click", x, y, main);
        await sleep(40);
      }
      pointer("dblclick", x, y, main);
      await frames(2);
    }

    /** The textarea reports `value` with the caret at `caret` (one input event, as typing). */
    function typed(el: HTMLTextAreaElement, value: string, caret = value.length) {
      el.value = value;
      el.setSelectionRange(caret, caret);
      el.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: value.slice(Math.max(0, caret - 1), caret) }));
    }
    /** Puts the caret at `at` as a click or an arrow key would. */
    async function caretAt(at: number) {
      const el = textarea()!;
      el.setSelectionRange(at, at);
      el.dispatchEvent(new Event("select", { bubbles: true }));
      el.dispatchEvent(new KeyboardEvent("keyup", { bubbles: true, key: "ArrowRight" }));
      await sleep(400);
    }
    async function written(before: Uint8Array, what: string): Promise<Uint8Array> {
      const now = await waitFor(async () => {
        const b = await fileBytes(abs);
        return sameBytes(b, before) ? null : b;
      }, `${what} written to the file`, 15_000);
      await sleep(500);
      return now;
    }

    const ok = await h.step("ocf-s1", "Slide: type a two-word title", `Open the deck, double-click the title of slide 1, select it all and type "${TITLE}": the file has the title in the first paragraph.`, async (s) => {
      const p = await projectWith(h, "Caret format QA", [["deck-pptx", DECK], ["edit-docx", DOC]]);
      absOf = p.abs;
      abs = p.abs(DECK);
      pid = p.project.id;
      await openFromTree(DECK);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(6, 20_000);
      current = await fileBytes(abs);
      await doubleClickTitle();
      const el = await waitFor(() => textarea(), "the typing textarea", 5000);
      el.setSelectionRange(0, el.value.length);
      for (let i = 1; i <= TITLE.length; i++) {
        typed(el, TITLE.slice(0, i));
        await sleep(15);
      }
      current = await written(current, "the typed title");
      await waitFor(() => isOn("fb-bold"), "the format commands to be enabled", 5000);
      s.check((await titleRuns()).map((r) => r.text).join("") === TITLE, `the file has the title ("${TITLE}")`);
      await verify(s, abs, "typing");
    });
    if (!ok) {
      for (const [id, short] of [["ocf-s2", "Slide: mid-word"], ["ocf-s3", "Slide: word edge and typing"], ["ocf-s4", "Slide: caret moved"]]) h.skip(id, short, "", "skipped: step ocf-s1 failed");
    } else {
      await h.step("ocf-s2", "Slide: ⌘B with the caret inside a word formats that word only", 'Put the caret inside "alpha" and press ⌘B: only the run "alpha" has an explicit bold attribute; " beta" has none.', async (s) => {
        await caretAt(2);
        s.check(textarea()!.selectionStart === 2 && textarea()!.selectionEnd === 2, "a caret, no selection");
        press("b", { meta: true }, textarea()!);
        current = await written(current, "⌘B in a word");
        const rs = await titleRuns();
        const marked = rs.filter((r) => hasB(r.rpr));
        s.check(marked.length === 1 && marked[0].text === "alpha", `only "alpha" has a bold attribute (${rs.map((r) => `${r.text}[${shape(r.rpr)}]`).join("|")})`);
        s.check(rs.map((r) => r.text).join("") === TITLE, "the title text is unchanged");
        await verify(s, abs, "⌘B in a word");
      });

      await h.step("ocf-s3", "Slide: ⌘B at a word's end waits for the typed text", 'Put the caret at the end of "beta" and press ⌘B: nothing is written. Type "abc": "abc" gets the format, "beta" does not.', async (s) => {
        await caretAt(TITLE.length);
        const before = await fileBytes(abs);
        const want = pressed("bold") ? 'b="0"' : 'b="1"';
        press("b", { meta: true }, textarea()!);
        await sleep(1200);
        s.check(sameBytes(await fileBytes(abs), before), "nothing was written by ⌘B at the word's edge");
        const el = textarea()!;
        typed(el, `${TITLE}abc`);
        current = await written(current, "the typed text");
        // The format follows the text once it is saved.
        const rs = await waitFor(async () => {
          const r = await titleRuns();
          return r.some((x) => x.text.endsWith("abc") && hasB(x.rpr)) ? r : null;
        }, '"abc" with a bold attribute', 15_000);
        const abc = rs.find((r) => r.text.endsWith("abc"))!;
        s.check(abc.text === "abc" && abc.rpr.includes(want), `the run "abc" has ${want} (${rs.map((r) => `${r.text}[${shape(r.rpr)}]`).join("|")})`);
        const beta = rs.filter((r) => r.text.includes("beta"));
        s.check(beta.length > 0 && beta.every((r) => !hasB(r.rpr)), `"beta" has no bold attribute of its own (${beta.map((r) => shape(r.rpr) || "-").join(",")})`);
        s.check(rs.map((r) => r.text).join("") === `${TITLE}abc`, "the text is alphabeta + abc, as typed");
        await verify(s, abs, "the pending format");
      });

      await h.step("ocf-s4", "Slide: the caret moved, the format is dropped", "At the end press ⌘I, move the caret to the start, go back to the end and type z: no run is italic.", async (s) => {
        const el0 = textarea()!;
        const end = el0.value.length;
        await caretAt(end);
        press("i", { meta: true }, textarea()!);
        await sleep(600);
        await caretAt(0);
        await caretAt(end);
        typed(textarea()!, `${textarea()!.value}z`);
        current = await written(current, "the typed z");
        await sleep(1500);
        const xml = (await zipPart(abs, SLIDE_PART)) ?? "";
        const rs = await titleRuns();
        s.check(rs.map((r) => r.text).join("").endsWith("z"), "the z is in the file");
        s.check(!/\bi="1"/.test(xml), "no run of the slide is italic");
        await verify(s, abs, "typing after the caret moved");
        press("Escape", {}, textarea()!);
        await sleep(400);
      });
    }

    // ─── Word ───
    let docAbs = "";
    const find = (ps: BodyPara[], start: string) => ps.find((p) => p.text.startsWith(start));
    /** (on, off) text of the paragraph for the run property `prop`. */
    function split(p: BodyPara | undefined, prop: string) {
      const rs = p ? runs(p.el, prop) : [];
      return { on: rs.filter((r) => r.on).map((r) => r.text).join(""), off: rs.filter((r) => !r.on).map((r) => r.text).join("") };
    }

    const wOk = await h.step("ocf-w1", "Word: ⌘B with the caret inside a word formats that word only", 'Open the .docx, put the caret inside "vào" and press ⌘B: only "vào" is bold in the file.', async (s) => {
      docAbs = absOf(DOC);
      if (!docAbs) throw new Error("the project was not made (step ocf-s1)");
      await openFromTree(DOC);
      await wordReady();
      const before = await fileBytes(docAbs);
      await clickText(paraIndex(P2), 14);
      s.check(!wordView().selection.range.value, "a caret, no selection");
      await wordKey("b", { meta: true });
      await waitFor(async () => !sameBytes(await fileBytes(docAbs), before), "the bold written", 10_000);
      await wordIdle();
      const { paras } = await fileShows(docAbs, (ps) => split(find(ps, "Đoạn hai"), "b").on === "vào", 'the word "vào" bold', 10_000);
      const b = split(find(paras, "Đoạn hai"), "b");
      s.check(b.on === "vào", `only "vào" is bold ("${b.on}")`);
      s.check(b.off === "Đoạn hai nối  đây.", `the rest is not ("${b.off}")`);
      await verify(s, docAbs, "⌘B in a word");
    });
    if (!wOk) {
      for (const [id, short] of [["ocf-w2", "Word: word edge and typing"], ["ocf-w3", "Word: caret moved"]]) h.skip(id, short, "", "skipped: step ocf-w1 failed");
      return;
    }

    await h.step("ocf-w2", "Word: ⌘B at a word's end waits for the typed text", 'Put the caret at the end of "nối" and press ⌘B: nothing is written. Type "abc": "abc" is bold, "nối" is not.', async (s) => {
      await clickText(paraIndex("Đoạn hai"), 12);
      const before = await fileBytes(docAbs);
      await wordKey("b", { meta: true });
      await sleep(1200);
      s.check(sameBytes(await fileBytes(docAbs), before), "nothing was written by ⌘B at the word's edge");
      await typeText("abc");
      const { paras } = await fileShows(docAbs, (ps) => split(find(ps, "Đoạn hai"), "b").on === "abcvào", '"abc" bold in the file', 20_000);
      await wordIdle();
      const p = find(paras, "Đoạn hai nốiabc");
      const b = split(p, "b");
      s.check(!!p, `the typed text is in the paragraph ("${p?.text ?? ""}")`);
      s.check(b.on === "abcvào", `"abc" and "vào" are bold ("${b.on}")`);
      s.check(b.off.includes("nối") && !b.on.includes("nối"), `"nối" is not bold ("${b.off}")`);
      s.check(wordView().editor.undoStack.value.slice(-1)[0]?.kind === "format", "the format is one undo step after the text");
      await verify(s, docAbs, "the pending format");
    });

    await h.step("ocf-w3", "Word: the caret moved, the format is dropped", "At the start of the paragraph press ⌘I, click elsewhere in it, type z: nothing is italic.", async (s) => {
      await clickText(paraIndex("Đoạn hai"), 0);
      await wordKey("i", { meta: true });
      await sleep(600);
      await clickText(paraIndex("Đoạn hai"), 1);
      await typeText("z");
      await fileShows(docAbs, (ps) => !!find(ps, "Đzoạn hai"), "the typed z in the file", 15_000);
      await wordIdle();
      await sleep(1200);
      const xml = await documentXml(docAbs);
      const p = find(bodyParas(xml), "Đzoạn hai");
      s.check(split(p, "i").on === "", `no text is italic ("${split(p, "i").on}")`);
      s.check(!!p && p.text.includes("z"), "the z was typed");
      await verify(s, docAbs, "typing after the caret moved");
    });
  },
};

export default scenario;
