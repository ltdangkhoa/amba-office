/**
 * Text typed on a slide while somebody else changes the file (`deck-pptx`: slide 1 has the title
 * "Slide QA số 1" and one bullet). The second writer goes past the editor, right as the text is
 * typed, so that the text's own save meets a file that is no longer the one it was typed on. The
 * text stays open and says why; only a click writes it; a changed place is shown first; a place
 * that is gone cannot be written; a closed file offers the text.
 *
 * After every step the file is read from the disk: nothing is written that was not asked for.
 */
import type { PptxSlideLayout, SlideTextInfo } from "amba-office-vue/slides";
import { click, frames, sleep, waitFor } from "../dom";
import { closeFile, fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import type { Harness, StepContext } from "../harness";
import { hostCan, type QaDocument } from "../host";
import type { Scenario } from "../scenario";
import { fileSlides, inView, stripShows, viewer, viewTestId } from "../slides";

const FILE = "desk/Deck giu chu.pptx";
/** Longer than the pause after which typed text is saved. */
const PAUSE_MS = 1500;
const STEPS: Array<[id: string, short: string]> = [
  ["pk-1", "Somebody else changes another place"],
  ["pk-2", "Somebody else changes the same text"],
  ["pk-3", "Discard keeps the other text"],
  ["pk-4", "The shape is gone"],
  ["pk-5", "Close with a text that is not saved"],
];

/** A writer other than the editor on screen. Slides are 1-based, `shape` is the shape's id in the
 * file and `base` the version it changes; each rejects when nothing was written. */
export interface OtherWriter {
  setText(f: QaDocument, slide: number, shape: number, para: number, text: string, base: string): Promise<unknown>;
  deleteShape(f: QaDocument, slide: number, shape: number, base: string): Promise<unknown>;
  /** What the app shows about text a closed file did not get; null when it shows nothing. */
  keptNotice(): HTMLElement | null;
}

export const slideKeepText = (other: OtherWriter): Scenario => ({
  ref: "p-keep-text",
  title: "Text typed on a slide stays when somebody else changed the file",
  async run(h: Harness) {
    const p = await projectWith(h, "Slide keep text QA", [["deck-pptx", FILE]]);
    const abs = p.abs(FILE);
    const file: QaDocument = { projectId: p.project.id, path: FILE };
    const layout = () => hostCan("slideLayout")(file) as Promise<PptxSlideLayout>;
    const slideText = async () => (await fileSlides(abs))[0].text.normalize("NFC");
    const line = (l: PptxSlideLayout, has: string) => l.texts.find((t) => t.slide === 0 && t.shapePara === 0 && t.text.normalize("NFC").includes(has));
    const shapeOf = (t: SlideTextInfo) => Number(t.editShape ?? t.shape);
    const box = () => inView("slide-typing-input") as HTMLTextAreaElement | null;
    const bar = () => inView("slides-held");
    const why = () => inView("slides-held-why")?.textContent?.normalize("NFC") ?? "";

    function pointer(type: string, x: number, y: number, target: EventTarget) {
      const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") ? 1 : 0, pointerId: 1, pointerType: "mouse", isPrimary: true };
      target.dispatchEvent(new (type.startsWith("pointer") ? PointerEvent : MouseEvent)(type, init));
    }

    /** Double-clicks the line with `has` and returns the box it is typed in. */
    async function open(has: string): Promise<HTMLTextAreaElement> {
      const l = await layout();
      const t = line(l, has);
      if (!t) throw new Error(`no line with "${has}" on slide 1`);
      const main = await viewTestId("slides-main");
      const r = main.getBoundingClientRect();
      const k = r.width / l.width;
      const [x, y] = [r.left + (t.rect.x + Math.min(t.rect.w / 4, 40)) * k, r.top + (t.rect.y + t.rect.h / 2) * k];
      await sleep(600);
      for (let i = 0; i < 2; i++) {
        pointer("pointerdown", x, y, main);
        pointer("mousedown", x, y, main);
        pointer("pointerup", x, y, window);
        pointer("mouseup", x, y, main);
        pointer("click", x, y, main);
        await sleep(40);
      }
      pointer("dblclick", x, y, main);
      const el = await waitFor(box, "the typing box", 5000);
      if (!el.value.normalize("NFC").includes(has)) throw new Error(`the box holds "${el.value}", not "${has}"`);
      return el;
    }

    /** Types `mine` over the line with `has`, while `change` writes to the file; resolves with the
     * bar that says it is not saved. */
    async function typeDuring(has: string, mine: string, change: (l: PptxSlideLayout) => Promise<unknown>): Promise<HTMLElement> {
      const el = await open(has);
      const l = await layout();
      const theirs = change(l);
      el.value = mine;
      el.setSelectionRange(mine.length, mine.length);
      el.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: mine.slice(-1) }));
      await theirs;
      return waitFor(bar, "the bar of a text that is not saved", 10_000);
    }

    const setText = (has: string, text: string) => (l: PptxSlideLayout) => {
      const t = line(l, has)!;
      return other.setText(file, 1, shapeOf(t), t.shapePara!, text, l.fileVersion);
    };
    const barState = (state: string) => waitFor(() => bar()?.dataset.state === state, `the bar saying "${state}"`, 10_000);

    /** A pause and a press beside the text write nothing, and the box keeps its text. */
    async function staysOpen(s: StepContext, mine: string) {
      const before = await fileBytes(abs);
      const main = await viewTestId("slides-main");
      const r = main.getBoundingClientRect();
      pointer("pointerdown", r.left + 3, r.top + 3, main);
      pointer("pointerup", r.left + 3, r.top + 3, window);
      await sleep(PAUSE_MS);
      s.check(box()?.value === mine, `the box still holds "${mine}" ("${box()?.value}")`);
      s.check(sameBytes(await fileBytes(abs), before), "nothing is written by itself");
    }

    async function save() {
      const b = await waitFor(() => {
        const el = inView("slides-held-save") as HTMLButtonElement | null;
        return el && !el.disabled ? el : null;
      }, "the save button", 10_000);
      click(b);
      await waitFor(() => !bar(), "the bar to go", 15_000);
      await frames(2);
    }

    async function verify(s: StepContext) {
      const v = await officeVerify(abs);
      s.check(!v.problems.length, `the Office verifier passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    }

    const skipFrom = (n: number, failed: string) => STEPS.slice(n).forEach(([id, short]) => h.skip(id, short, "", `skipped: step ${failed} failed`));

    let ok = await h.step(...STEPS[0], "The title is typed over while somebody else changes the bullet: the box keeps the text and a bar says it is not saved. A pause and a press beside it write nothing. \"Save\" writes the title, and the other change is still there.", async (s) => {
      await openFromTree(FILE);
      await viewTestId("slides-thumbs", 20_000);
      await stripShows(6, 20_000);
      await typeDuring("Slide QA số 1", "Tiêu đề của tôi", setText("Nội dung slide 1", "Dòng của người khác"));
      await barState("same");
      await staysOpen(s, "Tiêu đề của tôi");
      const held = await slideText();
      s.check(held.includes("Dòng của người khác") && !held.includes("Tiêu đề của tôi"), `the file before saving: ${held}`);
      await s.shot("keep-text-bar");
      await save();
      const now = await slideText();
      s.check(now.includes("Tiêu đề của tôi") && now.includes("Dòng của người khác"), `the file after saving: ${now}`);
      await verify(s);
    });
    if (!ok) return skipFrom(1, "pk-1");

    ok = await h.step(...STEPS[1], "The title is typed over while somebody else changes the same title: the bar shows their text before anything is written over it. Only the button replaces it.", async (s) => {
      await typeDuring("Tiêu đề của tôi", "Bản của tôi", setText("Tiêu đề của tôi", "Bản của người khác"));
      await barState("changed");
      s.check(why().includes("Bản của người khác"), `the bar shows their text: ${why()}`);
      await staysOpen(s, "Bản của tôi");
      s.check((await slideText()).includes("Bản của người khác"), "the file still has their text");
      await s.shot("keep-text-changed");
      await save();
      const now = await slideText();
      s.check(now.includes("Bản của tôi") && !now.includes("Bản của người khác"), `the file after replacing: ${now}`);
      await verify(s);
    });
    if (!ok) return skipFrom(2, "pk-2");

    ok = await h.step(...STEPS[2], "The same again, but the text is discarded: the file keeps the other text and the slide shows it.", async (s) => {
      await typeDuring("Bản của tôi", "Bỏ đi", setText("Bản của tôi", "Bản giữ lại"));
      await barState("changed");
      const before = await fileBytes(abs);
      click(await viewTestId("slides-held-discard"));
      await waitFor(() => !bar() && !box(), "the box and the bar to go", 5000);
      await sleep(PAUSE_MS);
      s.check(sameBytes(await fileBytes(abs), before), "the file is as the other writer left it");
      s.check(!!line(await layout(), "Bản giữ lại"), "the slide has the other text");
    });
    if (!ok) return skipFrom(3, "pk-3");

    ok = await h.step(...STEPS[3], "The bullet is typed over while somebody else deletes its shape: the bar says so and shows the text, there is a button to copy it and none to save it.", async (s) => {
      await typeDuring("Dòng của người khác", "Chữ mồ côi", (l) => other.deleteShape(file, 1, shapeOf(line(l, "Dòng của người khác")!), l.fileVersion));
      await barState("gone");
      s.check(why().includes("Chữ mồ côi"), `the bar shows the text: ${why()}`);
      s.check(!!inView("slides-held-copy") && !inView("slides-held-save"), "copy is there, save is not");
      await sleep(PAUSE_MS);
      const now = await slideText();
      s.check(now.includes("Bản giữ lại") && !now.includes("Chữ mồ côi") && !now.includes("Dòng của người khác"), `the file: ${now}`);
      await s.shot("keep-text-gone");
      click(await viewTestId("slides-held-discard"));
      await waitFor(() => !bar(), "the bar to go", 5000);
    });
    if (!ok) return skipFrom(4, "pk-4");

    await h.step(...STEPS[4], "The file is closed while a text is not saved: it is not written, and a notice of the app offers it.", async (s) => {
      s.check(!other.keptNotice(), "no such notice before");
      await typeDuring("Bản giữ lại", "Chữ lúc đóng", setText("Bản giữ lại", "Bản sau cùng"));
      await barState("changed");
      await closeFile(FILE);
      const notice = await waitFor(other.keptNotice, "the notice with the text", 10_000);
      s.check((notice.textContent ?? "").normalize("NFC").includes("Chữ lúc đóng"), `the notice: ${notice.textContent}`);
      s.check(!viewer(), "the slide view is closed");
      const now = await slideText();
      s.check(now.includes("Bản sau cùng") && !now.includes("Chữ lúc đóng"), `the file: ${now}`);
      await s.shot("keep-text-closed");
    });
  },
});
