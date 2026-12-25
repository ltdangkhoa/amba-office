/**
 * Typing on a slide, on the synthetic deck (`qa_fixture` "deck-pptx": six 16:9
 * slides, slide 1 titled "Slide QA số 1" with one bullet).
 *
 * Every step drives the slide canvas as a person does: a double-click on the title (pointer
 * events at the painted text's place, the dblclick the WebView sends), text typed into the
 * hidden textarea with an IME composition for the last word (Telex: "dau" + sắc → "dấu"), Esc,
 * Enter and ⌘Z, and checks the file on disk (`ppt/slides/slide1.xml`) and the Office verifier
 * (`qa_office_check`) after every write. Undo takes the file back to the original bytes.
 */
import { byTestId, frames, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import type { Harness, StepContext } from "../harness";
import { hostCan } from "../host";
import { stripShows, viewer } from "../slides";
import type { Scenario } from "../scenario";

const FILE = "desk/Deck.pptx";
const SLIDE_PART = "ppt/slides/slide1.xml";
const TEXT_HEAD = "Tiếng Việt có ";
const TEXT = `${TEXT_HEAD}dấu`;

interface Line {
  shape: string;
  paragraph: number;
  slide: number;
  shapePara: number | null;
  text: string;
  rect: { x: number; y: number; w: number; h: number };
}

/** The `a:t` texts of the slide part on disk, in order. */
async function slideTexts(abs: string): Promise<string[]> {
  const xml = (await zipPart(abs, SLIDE_PART)) ?? "";
  return (xml.match(/<a:t>([^<]*)<\/a:t>/g) ?? []).map((t) => t.replace(/<\/?a:t>/g, ""));
}

const scenario: Scenario = {
  ref: "p3b-b",
  title: "Typing on a slide",
  async run(h: Harness) {
    let abs = "";
    let pid = "";
    let original: Uint8Array = new Uint8Array();
    let current: Uint8Array = new Uint8Array();
    const verdicts: string[] = [];
    let verified = 0;

    async function titleLine(): Promise<Line> {
      const l = await (hostCan("slideLayout")({ projectId: pid, path: FILE }, "vi") as Promise<{ texts: Line[] }>);
      const t = l.texts.find((x) => x.slide === 0 && x.shapePara === 0);
      if (!t) throw new Error("no title line in the layout");
      return t;
    }

    /** Client point inside the title line, 1 character in from its left edge. */
    async function titlePoint(): Promise<{ x: number; y: number }> {
      const [line, layout] = [await titleLine(), await (hostCan("slideLayout")({ projectId: pid, path: FILE }, "vi") as Promise<{ width: number }>)];
      const main = viewer()?.querySelector<HTMLElement>('[data-testid="slides-main"]');
      if (!main) throw new Error("no slide on screen");
      const r = main.getBoundingClientRect();
      const s = r.width / layout.width;
      return { x: r.left + (line.rect.x + Math.min(line.rect.w / 4, 40)) * s, y: r.top + (line.rect.y + line.rect.h / 2) * s };
    }

    const textarea = () => viewer()?.querySelector<HTMLTextAreaElement>('[data-testid="slide-typing-input"]') ?? null;

    function pointer(type: string, x: number, y: number, target: Element) {
      const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") ? 1 : 0, pointerId: 1, pointerType: "mouse", isPrimary: true };
      target.dispatchEvent(new (type.startsWith("pointer") ? PointerEvent : MouseEvent)(type, init));
    }

    /** A double-click as the WebView sends it: two presses, then `dblclick`. */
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

    /** What the textarea reports as the user types `value` (one input event). */
    function typed(el: HTMLTextAreaElement, value: string) {
      el.value = value;
      el.setSelectionRange(value.length, value.length);
      el.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: value.slice(-1) }));
    }

    async function written(before: Uint8Array, what: string): Promise<Uint8Array> {
      const now = await waitFor(async () => {
        const b = await fileBytes(abs);
        return sameBytes(b, before) ? null : b;
      }, `${what} written to the file`, 15_000);
      await sleep(300);
      return now;
    }

    async function verify(s: StepContext, after: string) {
      const v = await officeVerify(abs);
      verified++;
      if (v.problems.length) verdicts.push(`${after}: ${v.problems.join("; ")}`);
      s.check(!v.problems.length, `qa_office_check passes after ${after}${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    }

    const ok = await h.step("p3bb-1", "Double-click on the title edits it in place", "Open the deck and double-click the title of slide 1: the title is in edit mode, a caret shows over the slide and the keyboard goes to it.", async (s) => {
      const p = await projectWith(h, "Slide typing QA", [["deck-pptx", FILE]]);
      abs = p.abs(FILE);
      pid = p.project.id;
      await openFromTree(FILE);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(6, 20_000);
      original = await fileBytes(abs);
      current = original;
      s.must((await slideTexts(abs)).join(" ").includes("Slide QA số 1"), "the fixture's slide 1 is titled \"Slide QA số 1\"");
      const pt = await titlePoint();
      await doubleClick(pt.x, pt.y);
      const el = await waitFor(() => textarea(), "the typing textarea", 5000);
      s.check(document.activeElement === el, "the hidden textarea has the keyboard focus");
      s.check(el.value === "Slide QA số 1", `the textarea holds the title ("${el.value}")`);
      s.check(!!viewer()?.querySelector('[data-mark="edit"]'), "the paragraph is outlined as being edited");
      s.check(!!viewer()?.querySelector('[data-mark="sel"], [data-mark="caret"]'), "a caret or a selection is drawn over the slide");
      await s.shot();
    });
    if (!ok) {
      for (const [id, short] of [["p3bb-2", "Typing Vietnamese with IME saves"], ["p3bb-3", "Enter makes a new paragraph"], ["p3bb-4", "⌘Z restores the original bytes"], ["p3bb-5", "qa_office_check after each write"]]) h.skip(id, short, "", "skipped: step p3bb-1 failed");
      return;
    }

    await h.step("p3bb-2", "Typing Vietnamese (IME) saves on idle", `Select the whole title and type "${TEXT}" (the last word through an IME composition). Nothing is written during the composition; about half a second after the last key the file has the text and the slide repaints from it.`, async (s) => {
      const el = textarea()!;
      el.setSelectionRange(0, el.value.length);
      for (let i = 1; i <= TEXT_HEAD.length; i++) {
        typed(el, TEXT_HEAD.slice(0, i));
        await sleep(15);
      }
      el.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true, data: "" }));
      typed(el, `${TEXT_HEAD}dau`);
      el.dispatchEvent(new CompositionEvent("compositionupdate", { bubbles: true, data: "dau" }));
      await sleep(900);
      s.check(sameBytes(await fileBytes(abs), current), "nothing was written while the composition was open");
      typed(el, TEXT);
      el.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true, data: "dấu" }));
      current = await written(current, "the typed title");
      const got = await slideTexts(abs);
      s.check(got.join("").includes(TEXT) && !got.join(" ").includes("Slide QA số 1"), `the file has the new title (${got.join(" | ")})`);
      const l = await titleLine();
      s.check(l.text.normalize("NFC") === TEXT.normalize("NFC"), `the slide drawn from the file shows it ("${l.text}")`);
      await verify(s, "typing");
      await s.shot();
    });

    await h.step("p3bb-3", "Enter makes a new paragraph, Esc leaves", "Press Enter at the end of the title and type a second line: the title has two paragraphs in the file. Esc leaves edit mode.", async (s) => {
      const el = textarea();
      s.must(!!el, "the title is still in edit mode");
      const box = el!;
      box.setSelectionRange(box.value.length, box.value.length);
      press("Enter", {}, box);
      current = await written(current, "the paragraph break");
      const next = textarea()!;
      s.check(next.value === "", "the textarea moved on to the new, empty paragraph");
      typed(next, "Dòng hai");
      await waitFor(async () => (await slideTexts(abs)).join(" ").includes("Dòng hai"), "the second line in the file", 15_000);
      await sleep(300);
      current = await fileBytes(abs);
      const xml = (await zipPart(abs, SLIDE_PART)) ?? "";
      s.check(xml.includes("Dòng hai"), "the file has the second line");
      s.check(xml.includes(TEXT), "and still the first");
      press("Escape", {}, next);
      await sleep(400);
      s.check(!textarea(), "Esc left edit mode");
      await verify(s, "Enter");
      await s.shot();
    });

    await h.step("p3bb-4", "⌘Z restores the original bytes", "⌘Z once per saved step: the file is byte-identical to the original again.", async (s) => {
      const root = viewer()!;
      let presses = 0;
      while (!sameBytes(current, original) && presses < 6) {
        root.focus({ preventScroll: true });
        press("z", { meta: true }, root);
        presses++;
        current = await written(current, `⌘Z ${presses}`);
        await verify(s, `⌘Z ${presses}`);
      }
      s.check(sameBytes(current, original), `after ${presses} × ⌘Z the file is byte-identical to the original (${current.length} vs ${original.length} bytes)`);
      s.check((await slideTexts(abs)).join(" ").includes("Slide QA số 1"), "the title is \"Slide QA số 1\" again");
      await s.shot();
    });

    await h.step("p3bb-5", "qa_office_check passes after each write", "After every write above (typing, Enter, each ⌘Z) the Office verifier passes on the file on disk.", async (s) => {
      s.must(verified > 0, `the verifier ran ${verified} times`);
      s.check(!verdicts.length, verdicts.length ? `verifier problems: ${verdicts.join(" | ")}` : "the verifier passed after every write");
      s.check(!!byTestId("slide-deck-viewer"), "the slide view is still open");
    });
  },
};

export default scenario;
