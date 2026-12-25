/** Typing on a slide as a person does, for the studio's own scenarios on the synthetic deck. */
import type { SlideProbe, SlideProbeParagraph } from "amba-office-vue/slides";
import { frames, press, sleep, waitFor } from "amba-office-qa/dom";
import { inView, viewer, viewTestId } from "amba-office-qa/slides";
import { zipPart } from "amba-office-qa/files";

/** The probe of the deck on the screen. */
function probe(): SlideProbe {
  const all = (window as unknown as { __ambaSlideViewers?: { el?: HTMLElement; probe: SlideProbe }[] }).__ambaSlideViewers ?? [];
  const shown = all.find((v) => v.el && v.el === viewer());
  if (!shown) throw new Error("no deck is on the screen");
  return shown.probe;
}

const holds = (text: string) => (p: SlideProbeParagraph) => p.paragraph !== null && p.text.normalize("NFC").includes(text.normalize("NFC"));

/** Whether the slide on the screen shows `text`. */
export const slideShows = (text: string) => probe().paragraphs(probe().current()).some(holds(text));

/** The box a text of a slide is typed in, while one is open. */
export const typing = () => inView("slide-typing-input") as HTMLTextAreaElement | null;

/** Two presses and the double-click of the web view on the paragraph with `text`: it opens. */
export async function openText(text: string): Promise<HTMLTextAreaElement> {
  const at = await waitFor(() => {
    const p = probe().paragraphs(probe().current()).find(holds(text));
    return p && probe().point({ shape: p.shape, cell: p.cell, paragraph: p.paragraph!, offset: 1 });
  }, `"${text}" on the slide`);
  const main = await viewTestId("slides-main");
  const send = (type: string, target: EventTarget = main) => {
    const init = { bubbles: true, cancelable: true, composed: true, clientX: at.x, clientY: at.y, button: 0, buttons: type.endsWith("down") ? 1 : 0 };
    target.dispatchEvent(type.startsWith("pointer") ? new PointerEvent(type, { ...init, pointerId: 1, pointerType: "mouse", isPrimary: true }) : new MouseEvent(type, init));
  };
  // Clicks before these would count as the first of the two.
  await sleep(600);
  for (let i = 0; i < 2; i++) {
    send("pointerdown");
    send("mousedown");
    send("pointerup", window);
    send("mouseup");
    send("click");
    await sleep(40);
  }
  send("dblclick");
  const box = await waitFor(typing, "the box to type in", 5000);
  if (!box.value.normalize("NFC").includes(text.normalize("NFC"))) throw new Error(`the box holds "${box.value}", not "${text}"`);
  return box;
}

/** The whole text of an open box becomes `text`; the events are sent before this returns. */
export function typeIn(box: HTMLTextAreaElement, text: string) {
  box.focus();
  box.value = text;
  box.setSelectionRange(text.length, text.length);
  box.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: text.slice(-1) }));
}

/** Selects characters of the open box. */
export async function selectIn(box: HTMLTextAreaElement, from: number, to: number) {
  box.setSelectionRange(from, to);
  box.dispatchEvent(new Event("select", { bubbles: true }));
  await frames(2);
}

/** Esc: the open box closes. */
export async function leave() {
  const box = typing();
  if (box) press("Escape", {}, box);
  await waitFor(() => !typing(), "the box to close", 5000);
}

/** ⌘Z on the deck, or ⇧⌘Z. */
export async function undo(redo = false) {
  const deck = viewer()!;
  deck.focus({ preventScroll: true });
  press("z", { meta: true, shift: redo }, deck);
  await frames(2);
}

/** The texts of a part of the deck on the disk, one for each run. */
async function runs(abs: string, part: string): Promise<{ text: string; italic: boolean }[]> {
  const xml = await zipPart(abs, part);
  if (xml === null) return [];
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  const inNs = (e: Element | Document, name: string) => [...e.getElementsByTagNameNS("http://schemas.openxmlformats.org/drawingml/2006/main", name)];
  return inNs(doc, "r").map((r) => ({
    text: inNs(r, "t").map((t) => t.textContent ?? "").join("").normalize("NFC"),
    italic: inNs(r, "rPr").some((p) => ["1", "true"].includes(p.getAttribute("i") ?? "")),
  }));
}
/** The runs of slide 1 in the file. */
export const slideRuns = (abs: string) => runs(abs, "ppt/slides/slide1.xml");
/** The text of slide 1 in the file, and of its notes. */
export const slideText = async (abs: string) => (await slideRuns(abs)).map((r) => r.text).join("");
export const notesText = async (abs: string) => (await runs(abs, "ppt/notesSlides/notesSlide1.xml")).map((r) => r.text).join("");
