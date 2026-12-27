/**
 * The text format bar on a slide, on the synthetic deck (`qa_fixture`
 * "deck-pptx": six 16:9 slides, slide 1 titled "Slide QA số 1" with one bullet).
 *
 * Every step is a person's: a double-click on the title puts a word in edit mode and the
 * format commands of the Home tab can be used; ⌘B (a key event in the typing textarea), the size box, the
 * centre button and the bullets button of the bar write `slide_format_text`; the file on disk
 * (`ppt/slides/slide1.xml`: `a:rPr` of the word's run, `a:pPr` of the paragraphs) and the
 * Office verifier (`qa_office_check`) are checked after every write. ⌘Z takes each write back
 * until the file is byte-identical to the original.
 *
 * The template's title is bold and its body is bulleted by inheritance, so ⌘B on a title word
 * writes an explicit `b="0"` (the bar shows it pressed first) and the bullets button writes
 * `a:buNone` first, then `a:buChar`; the steps follow what the bar shows.
 */
import { frames, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import type { Harness, StepContext } from "../harness";
import { hostCan } from "../host";
import { inView, isGrey, isOn, stripShows, viewer } from "../slides";
import type { Scenario } from "../scenario";

const FILE = "desk/Deck.pptx";
const SLIDE_PART = "ppt/slides/slide1.xml";

interface Line {
  shape: string;
  paragraph: number;
  slide: number;
  shapePara: number | null;
  text: string;
  rect: { x: number; y: number; w: number; h: number };
}
interface Layout {
  width: number;
  texts: Line[];
}
interface Readout {
  bold: boolean | null;
  size: number | null;
  align: string | null;
  bullet: boolean | null;
}

/** The `a:p` blocks of a slide part with their pPr and runs (rPr attribute text, text). */
function paragraphs(xml: string): Array<{ ppr: string; runs: Array<{ rpr: string; text: string }>; text: string }> {
  return Array.from(xml.matchAll(/<a:p>(.*?)<\/a:p>/gs)).map((m) => {
    const runs = Array.from(m[1].matchAll(/<a:r>(.*?)<\/a:r>/gs)).map((r) => ({ rpr: r[1].match(/<a:rPr[^>]*>/)?.[0] ?? "", text: r[1].match(/<a:t>([^<]*)<\/a:t>/)?.[1] ?? "" }));
    return { ppr: m[1].match(/<a:pPr[^>]*?(?:\/>|>.*?<\/a:pPr>)/s)?.[0] ?? "", runs, text: runs.map((r) => r.text).join("") };
  });
}

const scenario: Scenario = {
  ref: "p3-format-bar",
  title: "Text format bar on a slide",
  async run(h: Harness) {
    let abs = "";
    let pid = "";
    let original: Uint8Array = new Uint8Array();
    let current: Uint8Array = new Uint8Array();
    let word = "";
    let wasBold = false;
    const verdicts: string[] = [];
    let verified = 0;

    const layout = () => hostCan("slideLayout")({ projectId: pid, path: FILE }, "vi") as Promise<Layout>;
    const textarea = () => viewer()?.querySelector<HTMLTextAreaElement>('[data-testid="slide-typing-input"]') ?? null;
    const control = (id: string) => inView(`fb-${id}`);
    const xml = async () => (await zipPart(abs, SLIDE_PART)) ?? "";
    const titlePara = async () => paragraphs(await xml()).find((p) => p.text.includes("Slide")) ?? null;
    const bodyPara = async () => paragraphs(await xml()).find((p) => p.text.length && !p.text.includes("Slide")) ?? null;
    const pressed = (id: string) => control(id)?.getAttribute("aria-pressed") === "true";

    async function lineOf(which: "title" | "body"): Promise<Line> {
      const l = await layout();
      const first = l.texts.find((x) => x.slide === 0 && x.shapePara === 0);
      const t = which === "title" ? first : l.texts.find((x) => x.slide === 0 && x.shapePara !== null && x.shape !== first?.shape);
      if (!t) throw new Error(`no ${which} line in the layout`);
      return t;
    }

    async function pointOn(which: "title" | "body"): Promise<{ x: number; y: number }> {
      const [line, l] = [await lineOf(which), await layout()];
      const main = viewer()?.querySelector<HTMLElement>('[data-testid="slides-main"]');
      if (!main) throw new Error("no slide on screen");
      const r = main.getBoundingClientRect();
      const s = r.width / l.width;
      return { x: r.left + (line.rect.x + Math.min(line.rect.w / 4, 40)) * s, y: r.top + (line.rect.y + line.rect.h / 2) * s };
    }

    function pointer(type: string, x: number, y: number, target: Element) {
      const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") ? 1 : 0, pointerId: 1, pointerType: "mouse", isPrimary: true };
      target.dispatchEvent(new (type.startsWith("pointer") ? PointerEvent : MouseEvent)(type, init));
    }

    async function doubleClick(x: number, y: number) {
      const main = viewer()!.querySelector<HTMLElement>('[data-testid="slides-main"]')!;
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

    /** The readout the file gives for the paragraph and range now selected in the session. */
    async function readout(shape: number, para: number, from: number, to: number): Promise<Readout> {
      return hostCan("slideFormat")({ projectId: pid, path: FILE }, 1, shape, para, from, to);
    }

    async function written(before: Uint8Array, what: string): Promise<Uint8Array> {
      const now = await waitFor(async () => {
        const b = await fileBytes(abs);
        return sameBytes(b, before) ? null : b;
      }, `${what} written to the file`, 15_000);
      await sleep(400);
      return now;
    }

    async function verify(s: StepContext, after: string) {
      const v = await officeVerify(abs);
      verified++;
      if (v.problems.length) verdicts.push(`${after}: ${v.problems.join("; ")}`);
      s.check(!v.problems.length, `qa_office_check passes after ${after}${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    }

    /** Presses a bar button as a person does (the mouse keeps the focus in the text). */
    function clickBar(id: string) {
      const b = control(id);
      if (!b) throw new Error(`no ${id} button in the bar`);
      pointer("mousedown", 0, 0, b);
      b.click();
    }

    const ok = await h.step("p3fb-1", "Double-click a title word: the text format can be used", "Open the deck and double-click a word of the title of slide 1: the word is selected and bold, italic, underline, strike, size, colour, alignment and bullets in the toolbar's Home tab, grey before, can be used; they show the title's own size.", async (s) => {
      const p = await projectWith(h, "Slide format QA", [["deck-pptx", FILE]]);
      abs = p.abs(FILE);
      pid = p.project.id;
      await openFromTree(FILE);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(6, 20_000);
      original = await fileBytes(abs);
      current = original;
      s.must(isGrey("fb-bold"), "the format commands are grey while nothing is being edited");
      const pt = await pointOn("title");
      await doubleClick(pt.x, pt.y);
      const el = await waitFor(() => textarea(), "the typing textarea", 5000);
      word = el.value.slice(el.selectionStart ?? 0, el.selectionEnd ?? 0);
      s.check(word.length > 0 && word.length < el.value.length, `a word of the title is selected ("${word}")`);
      await waitFor(() => isOn("fb-bold"), "the format commands to be enabled", 5000);
      const size = await waitFor(() => (control("size") as HTMLInputElement | null)?.value === "36", "the bar reading the title's size (36)", 5000).catch(() => false);
      s.check(!!size, "the bar shows the title's size, 36");
      wasBold = pressed("bold");
      s.check(wasBold, "the bar shows the template's bold title as pressed");
      const bar = inView("tool-bar-home")!.getBoundingClientRect();
      const main = viewer()!.querySelector<HTMLElement>('[data-testid="slides-main"]')!.getBoundingClientRect();
      s.check(bar.width > 100 && bar.height > 10, `the bar is on screen (${Math.round(bar.width)}×${Math.round(bar.height)} px)`);
      s.check(bar.bottom <= main.top + 1, `the bar is above the slide (${Math.round(bar.bottom)} ≤ ${Math.round(main.top)})`);
      await s.shot();
    });
    if (!ok) {
      for (const [id, short] of [["p3fb-2", "⌘B"], ["p3fb-3", "Size 40"], ["p3fb-4", "Centre"], ["p3fb-5", "Bullets"], ["p3fb-6", "File on disk"], ["p3fb-7", "Undo"]]) h.skip(id, short, "", "skipped: step p3fb-1 failed");
      return;
    }

    await h.step("p3fb-2", "⌘B on the selected word changes only that word", `With the word selected press ⌘B: the file has an explicit bold ${wasBold ? "off" : "on"} on that word's run only, split from the rest of the title, and the bar follows.`, async (s) => {
      const el = textarea()!;
      press("b", { meta: true }, el);
      current = await written(current, "⌘B");
      const t = await titlePara();
      s.must(!!t, "the title paragraph is in the file");
      const want = wasBold ? 'b="0"' : 'b="1"';
      const hit = t!.runs.filter((r) => r.rpr.includes(want));
      s.check(hit.length === 1 && hit[0].text === word, `exactly the run "${word}" has ${want} (${t!.runs.map((r) => `${r.text}[${r.rpr.includes("b=") ? "b" : ""}]`).join("|")})`);
      s.check(t!.runs.length >= 2 && t!.text.includes("Slide QA"), "the title is still whole, in several runs");
      await waitFor(() => pressed("bold") === !wasBold, "the bar showing the new bold state", 5000).catch(() => null);
      s.check(pressed("bold") === !wasBold, "the bold button follows the file");
      s.check(document.activeElement === textarea(), "the keyboard is still in the text");
      await verify(s, "⌘B");
      await s.shot();
    });

    await h.step("p3fb-3", "Size 40 from the size box", "Type 40 in the size box and confirm: the word's run gets sz=\"4000\".", async (s) => {
      const box = control("size") as HTMLInputElement;
      box.focus();
      box.value = "40";
      box.dispatchEvent(new Event("input", { bubbles: true }));
      box.dispatchEvent(new Event("change", { bubbles: true }));
      current = await written(current, "the size");
      const t = await titlePara();
      const hit = t!.runs.filter((r) => r.rpr.includes('sz="4000"'));
      s.check(hit.length === 1 && hit[0].text === word, `only the run "${word}" has sz="4000" (${t!.runs.map((r) => r.rpr.match(/sz="(\d+)"/)?.[1] ?? "-").join(",")})`);
      s.check(document.activeElement === textarea(), "the keyboard went back to the text after the size box");
      await verify(s, "size 40");
    });

    await h.step("p3fb-4", "Centre align", "Press the centre button: the title paragraph gets algn=\"ctr\".", async (s) => {
      clickBar("align:center");
      current = await written(current, "the alignment");
      const t = await titlePara();
      s.check(t!.ppr.includes('algn="ctr"'), `the title's pPr has algn="ctr" (${t!.ppr})`);
      await waitFor(() => pressed("align:center"), "the centre button pressed", 5000).catch(() => null);
      s.check(pressed("align:center"), "the centre button shows pressed");
      await verify(s, "centre");
    });

    await h.step("p3fb-5", "Bullets on in the body placeholder", "Esc, double-click the body line and press the bullets button until it is on: the body paragraph has a:buChar (the template's body is bulleted already, so the first press writes a:buNone and the second a:buChar).", async (s) => {
      press("Escape", {}, textarea()!);
      await sleep(500);
      s.check(!textarea(), "Esc left edit mode");
      const pt = await pointOn("body");
      await doubleClick(pt.x, pt.y);
      await waitFor(() => textarea(), "the body in edit mode", 5000);
      await waitFor(() => (control("size") as HTMLInputElement | null)?.value === "20", "the bar reading the body's size (20)", 5000).catch(() => null);
      await waitFor(() => isOn("fb-bullets"), "the bullets button to be enabled", 5000);
      s.check(pressed("bullets"), "the bar shows the body's inherited bullet as on");
      const seen: string[] = [];
      for (let i = 0; i < 2 && !(i > 0 && pressed("bullets")); i++) {
        clickBar("bullets");
        current = await written(current, `bullets press ${i + 1}`);
        const b = await bodyPara();
        seen.push(b?.ppr.includes("buNone") ? "buNone" : b?.ppr.includes("buChar") ? "buChar" : "-");
        await waitFor(() => pressed("bullets") === (seen[i] === "buChar"), "the bullets button following the file", 5000).catch(() => null);
        await verify(s, `bullets press ${i + 1}`);
      }
      const b = await bodyPara();
      s.check(!!b?.ppr.includes("buChar") && !b.ppr.includes("buNone"), `the body paragraph ends with a:buChar and no a:buNone (${seen.join(" → ")})`);
      s.check(pressed("bullets"), "the bullets button shows on");
      await s.shot();
    });

    await h.step("p3fb-6", "The saved file has the format", "Read the file from disk again and ask the host for the format of the title word: bold flipped, 40 pt, centred; the body is bulleted.", async (s) => {
      press("Escape", {}, textarea()!);
      await sleep(500);
      const l = await layout();
      const title = l.texts.find((x) => x.slide === 0 && x.shapePara === 0)!;
      const idx = Array.from(title.text).join("").indexOf(word);
      const r = await readout(Number(title.shape), 0, idx, idx + Array.from(word).length);
      s.check(r.bold === !wasBold, `the host reads bold=${r.bold} for "${word}"`);
      s.check(r.size === 40, `the host reads size=${r.size}`);
      s.check(r.align === "center", `the host reads align=${r.align}`);
      const rest = await readout(Number(title.shape), 0, 0, 1);
      s.check(rest.size === 40 || rest.size === 36, "another word of the title keeps a size of its own");
      const body = await lineOf("body");
      const br = await readout(Number(body.shape), 0, 0, 1);
      s.check(br.bullet === true, `the host reads bullet=${br.bullet} for the body`);
      const t = await titlePara();
      s.check(t!.runs.some((x) => x.rpr.includes('sz="4000"') && x.text === word), "slide1.xml has the sized run");
    });

    await h.step("p3fb-7", "⌘Z takes every write back", "⌘Z once per write: the bold change goes away with the others and the file is byte-identical to the original.", async (s) => {
      const root = viewer()!;
      let presses = 0;
      while (!sameBytes(current, original) && presses < 10) {
        root.focus({ preventScroll: true });
        press("z", { meta: true }, root);
        presses++;
        current = await written(current, `⌘Z ${presses}`);
        await verify(s, `⌘Z ${presses}`);
      }
      s.check(sameBytes(current, original), `after ${presses} × ⌘Z the file is byte-identical to the original`);
      const t = await titlePara();
      s.check(!t!.runs.some((r) => r.rpr.includes("b=")) && t!.runs.length === 1, "no run carries a bold attribute any more, the title is one run again");
      s.must(verified > 0, `the verifier ran ${verified} times`);
      s.check(!verdicts.length, verdicts.length ? `verifier problems: ${verdicts.join(" | ")}` : "the verifier passed after every write");
    });
  },
};

export default scenario;
