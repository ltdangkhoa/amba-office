/**
 * Viewing a company deck: zoom, find across slides and copy text, through the real UI
 * (keyboard shortcuts, the zoom control, the find bar, a drag across text on the slide). It opens
 * the round-trip fixture (`qa_fixture` "deck-roundtrip-pptx", see `p-deck-roundtrip`) and writes
 * nothing. The system clipboard is replaced by a recorder (`recordClipboard`), so the hidden QA
 * window never touches the person's clipboard.
 */

import { click, frames, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes } from "../files";
import type { Harness } from "../harness";
import { hostCan } from "../host";
import { stripShows, texts, viewer } from "../slides";
import { recordClipboard } from "../wordHunt";
import type { Scenario } from "../scenario";

const FILE = "desk/AnPhat-Q4.pptx";
const SLIDES = 7;
/** On slide 3 (a bullet) and slide 4 (a table cell). */
const WORD = "Miền Nam";
/** The first body paragraph of the last slide. */
const LINE = "Mở chi nhánh Đà Nẵng";
const LAST_SLIDE = ["Kế hoạch 2027", LINE, "Ra mắt sản phẩm mới"].join("\n");

interface Line {
  slide: number;
  text: string;
  rect: { x: number; y: number; w: number; h: number };
}

function pointer(type: string, x: number, y: number, target: EventTarget) {
  const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") || type.endsWith("move") ? 1 : 0, pointerId: 1, pointerType: "mouse", isPrimary: true };
  target.dispatchEvent(new (type.startsWith("pointer") ? PointerEvent : MouseEvent)(type, init));
}

const scenario: Scenario = {
  ref: "p-deck-view",
  title: "Deck view: zoom, find across slides, copy text",
  async run(h: Harness) {
    let abs = "";
    let pid = "";
    let before = new Uint8Array();
    const root = () => viewer()!;
    const main = () => root().querySelector<HTMLElement>('[data-testid="slides-main"]')!;
    const width = () => main().getBoundingClientRect().width;
    /** The zoom control sits in the preview header or in the viewer's own bar. */
    const zoomCtl = (id: string) => document.querySelector<HTMLElement>(`[data-testid="slides-zoom${id}"]`);
    /** Whether the fit button says that it is on: pressed, or by the class where the app's button has no pressed state. Null without the button. */
    const fitOn = () => {
      const b = zoomCtl("-fit");
      return b && (b.hasAttribute("aria-pressed") ? b.getAttribute("aria-pressed") === "true" : b.classList.contains("active"));
    };
    const percent = () => Number((zoomCtl("")?.textContent ?? "").replace(/\D/g, ""));
    const onSlide = (n: number) => texts("slides_slide_of", { slide: n, total: SLIDES }).includes(root().querySelector('[data-testid="slides-indicator"]')?.textContent?.trim() ?? "");
    const marks = (kind: string) => main().querySelectorAll(`.slide-mark[data-mark="${kind}"]`).length;
    const settle = async () => {
      await frames(3);
      await sleep(120);
    };

    const opened = await h.step("pdv-1", "Open the company deck", "Open AnPhat-Q4.pptx: 7 slides in the strip, slide 1 on screen, fitted to the window.", async (s) => {
      const p = await projectWith(h, "Deck view QA", [["deck-roundtrip-pptx", FILE]]);
      abs = p.abs(FILE);
      pid = p.project.id;
      await openFromTree(FILE);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(SLIDES, 20_000);
      before = await fileBytes(abs);
      await waitFor(() => main() && width() > 0, "the slide on screen", 10_000);
      s.check(onSlide(1), "slide 1 is on screen");
      s.check(fitOn() === true, `fit to window is on (${percent()} %)`);
      await s.shot();
    });
    if (!opened) return;

    await h.step("pdv-2", "Zoom in, out and back to fit", "⌘+ makes the slide larger and raises the zoom percent; ⌘− twice makes it smaller; the − and + buttons step it too; ⌘0 and the fit button restore the fitted size.", async (s) => {
      root().focus();
      const [w0, p0] = [width(), percent()];
      press("=", { meta: true }, root());
      await settle();
      s.check(width() > w0 + 1 && percent() > p0, `⌘+: ${p0} % → ${percent()} %, ${Math.round(w0)} → ${Math.round(width())} px`);
      s.check(fitOn() === false, "fit is off after zooming");
      // The QA window is narrow (fit can sit below the 50 % floor): zoom in to 100 % first, so
      // that there is room to zoom out.
      for (let i = 0; i < 8 && percent() < 100; i++) {
        press("=", { meta: true }, root());
        await settle();
      }
      const [w1, p1] = [width(), percent()];
      s.check(p1 >= 100, `⌘+ repeated reaches ${p1} %`);
      press("-", { meta: true }, root());
      press("-", { meta: true }, root());
      await settle();
      const [w2, p2] = [width(), percent()];
      s.check(w2 < w1 - 1 && p2 < p1, `⌘− twice: ${p1} % → ${p2} %`);
      click(zoomCtl("-out")!);
      await settle();
      const [w3, p3] = [width(), percent()];
      s.check(w3 < w2 - 1 && p3 < p2, `the − button: ${p2} % → ${p3} %`);
      click(zoomCtl("-in")!);
      await settle();
      s.check(width() > w3 + 1 && percent() > p3, `the + button: ${p3} % → ${percent()} %`);
      press("0", { meta: true }, root());
      await settle();
      s.check(Math.abs(width() - w0) <= 1 && fitOn() === true, `⌘0 restores the fitted size (${Math.round(width())} px, ${percent()} %)`);
      press("=", { meta: true }, root());
      await settle();
      click(zoomCtl("-fit")!);
      await settle();
      s.check(Math.abs(width() - w0) <= 1, `the fit button restores the fitted size (${Math.round(width())} px)`);
      await s.shot();
    });

    await h.step("pdv-3", "Find across slides", `⌘F opens the find bar; typing "${WORD}" (on slides 3 and 4) moves to slide 3 and marks the hit; Enter goes to the hit on slide 4; Shift+Enter and the previous button go back; the next button goes forward; Esc closes the bar, clears the marks and gives the keys back to the slide.`, async (s) => {
      root().focus();
      press("f", { meta: true }, root());
      const input = (await testId("slides-find-input", root(), 5000)) as HTMLInputElement;
      await settle();
      s.check(document.activeElement === input, "the find field has the focus");
      input.value = WORD;
      input.dispatchEvent(new Event("input", { bubbles: true }));
      await settle();
      const count = () => root().querySelector('[data-testid="slides-find-count"]')?.textContent?.trim() ?? "";
      s.check(onSlide(3) && count() === "1/2" && marks("current") === 1, `typing moves to slide 3 and marks the hit (count ${count()}, ${marks("current")} current mark)`);
      press("Enter", {}, input);
      await settle();
      s.check(onSlide(4) && count() === "2/2" && marks("current") === 1, `Enter: slide 4, hit ${count()}`);
      press("Enter", { shift: true }, input);
      await settle();
      s.check(onSlide(3) && count() === "1/2", `Shift+Enter: slide 3, hit ${count()}`);
      click(await testId("slides-find-next", root()));
      await settle();
      s.check(onSlide(4) && count() === "2/2", `the next button: slide 4, hit ${count()}`);
      click(await testId("slides-find-prev", root()));
      await settle();
      s.check(onSlide(3) && count() === "1/2", `the previous button: slide 3, hit ${count()}`);
      await s.shot();
      press("Escape", {}, input);
      await settle();
      s.check(!root().querySelector('[data-testid="slides-findbar"]'), "Esc closes the find bar");
      s.check(marks("current") + marks("find") === 0, "no find marks are left");
      s.check(document.activeElement === root(), "the slide view has the focus again");
    });

    await h.step("pdv-4", "Copy text from a slide", `On the last slide (End), a drag across "${LINE}" selects it and ⌘C puts exactly that text on the clipboard; the copy button puts the whole slide's text there. The file is unchanged.`, async (s) => {
      const clip = recordClipboard();
      try {
        root().focus();
        press("End", {}, root());
        await settle();
        s.check(onSlide(SLIDES), "End goes to the last slide");
        const l = await (hostCan("slideLayout")({ projectId: pid, path: FILE }, "vi") as Promise<{ width: number; texts: Line[] }>);
        const line = l.texts.find((t) => t.slide === SLIDES - 1 && t.text.trim() === LINE);
        if (!line) return void s.check(false, `no line "${LINE}" in the layout`);
        const r = main().getBoundingClientRect();
        const k = r.width / l.width;
        const y = r.top + (line.rect.y + line.rect.h / 2) * k;
        const [x0, x1] = [r.left + (line.rect.x + 0.5) * k, r.left + (line.rect.x + line.rect.w + 2) * k];
        await sleep(600);
        pointer("pointerdown", x0, y, main());
        for (let i = 1; i <= 6; i++) pointer("pointermove", x0 + ((x1 - x0) * i) / 6, y, window);
        pointer("pointerup", x1, y, window);
        await settle();
        s.check(marks("sel") > 0, `the drag marks a selection on the slide (${marks("sel")} rects)`);
        press("c", { meta: true }, root());
        await waitFor(() => clip.text !== null, "the clipboard write", 3000).catch(() => null);
        s.check(clip.text?.trim() === LINE, `⌘C copies ${JSON.stringify(clip.text)}`);
        press("Escape", {}, root());
        clip.text = null;
        click(await testId("slides-copy", root()));
        await waitFor(() => clip.text !== null, "the clipboard write", 3000).catch(() => null);
        s.check(clip.text === LAST_SLIDE, `the copy button copies ${JSON.stringify(clip.text)}`);
        s.check(sameBytes(before, await fileBytes(abs)), "the file is unchanged");
        await s.shot();
      } finally {
        delete (navigator as unknown as Record<string, unknown>).clipboard;
      }
    });

    await h.step("pdv-5", "Zoom out steps down to fit", "From fit, ⌘+ up to 100 %; then ⌘− again and again: the zoom steps down and lands on the fitted size (fit on, the same width as at first), as in PowerPoint, even when fit is below 50 %; one more ⌘− stays there when fit is the smallest size, and goes on to the next fixed size when it is not.", async (s) => {
      root().focus();
      press("0", { meta: true }, root());
      await settle();
      const [w0, p0] = [width(), percent()];
      for (let i = 0; i < 10 && percent() < 100; i++) {
        press("=", { meta: true }, root());
        await settle();
      }
      s.check(percent() >= 100 && fitOn() === false, `zoomed in to ${percent()} %`);
      const seen: number[] = [];
      for (let i = 0; i < 12 && fitOn() === false; i++) {
        press("-", { meta: true }, root());
        await settle();
        seen.push(percent());
      }
      s.check(fitOn() === true && Math.abs(width() - w0) <= 1, `⌘− steps ${seen.join(" → ")} % and reaches fit (${p0} %, ${Math.round(width())} px)`);
      s.check(seen.every((p, i) => i === 0 || p < seen[i - 1]), "every step is smaller than the one before");
      press("-", { meta: true }, root());
      await settle();
      // 50 % is the smallest fixed size: a fit above it is a stop on the way down, not the end.
      const next = [75, 67, 50].find((z) => z < p0);
      if (p0 <= 50) s.check(fitOn() === true && Math.abs(width() - w0) <= 1, `one more ⌘− stays at fit (${percent()} %)`);
      else if (p0 <= 90) s.check(fitOn() === false && percent() === next && width() < w0, `one more ⌘− goes on from fit at ${p0} % to ${next} % (${percent()} %)`);
      else s.check(fitOn() === false && percent() < p0, `one more ⌘− goes on below fit at ${p0} % (${percent()} %)`);
      await s.shot();
    });
  },
};

export default scenario;
