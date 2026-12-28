/**
 * The format bars of Word and slides in the app's own window, as it opens: every control can be
 * pressed with the pointer, in the bar or in its "more" menu, and every popup is on the screen.
 * The widths a window can be made to are in `w-bar-narrow`.
 */
import type { SlideProbe } from "amba-office-vue/slides";
import { barReach } from "../barReach";
import { byTestId, frames, sleep, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import { bar } from "../grid";
import { inView, stripShows, viewer, viewTestId } from "../slides";
import { clickText, paraIndex, wordReady } from "../word";
import type { Scenario } from "../scenario";

const DOC = "desk/Bar.docx";
const DECK = "desk/Bar.pptx";
const TEXT = "Nội dung slide 1";

/** The middle of `TEXT` on the slide shown. */
function textPoint(): { x: number; y: number } | null {
  const all = (window as unknown as { __ambaSlideViewers?: { el?: HTMLElement; probe: SlideProbe }[] }).__ambaSlideViewers ?? [];
  const probe = all.find((v) => v.el && v.el === viewer())?.probe;
  const p = probe?.paragraphs(probe.current()).find((x) => x.paragraph !== null && x.text.normalize("NFC").includes(TEXT.normalize("NFC")));
  return p ? probe!.point({ shape: p.shape, cell: p.cell, paragraph: p.paragraph!, offset: 1 }) : null;
}

/** A double-click as the web view sends it. */
async function doubleClick(x: number, y: number, on: Element) {
  const send = (type: string, target: EventTarget = on) => {
    const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") ? 1 : 0 };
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
}

const scenario: Scenario = {
  ref: "bar-reach",
  title: "Every control of the Word and slide bars can be pressed",
  async run(h) {
    await projectWith(h, "Bar Reach QA", [["edit-docx", DOC], ["deck-pptx", DECK]]);
    await h.step("br-word", "Word bar", "Open a Word file in the window as it is and move the pointer to every control of the format bar and of its \"more\" menu: each is on top, and its popup too.", async (s) => {
      await openFromTree(DOC);
      await wordReady();
      await clickText(paraIndex("Đoạn hai"), 3);
      const r = await barReach(bar());
      s.check(r.lost.length === 0, `out of reach: ${r.lost.join(", ") || "none"}`);
      s.check(["pageBreak", "insertImage", "pageSetup", "headerFooter"].every((id) => [...r.inline, ...r.folded].includes(id)), `${Math.round(bar().clientWidth)} px: in the bar ${r.inline.join(", ")}; in the menu ${r.folded.join(", ")}`);
      await s.shot();
    });
    await h.step("br-slide", "Slide bar", "Double-click a text on a slide and move the pointer to every control of the bar over it: each is on top, and its popup too.", async (s) => {
      await openFromTree(DECK);
      const main = await viewTestId("slides-main", 20_000);
      await stripShows(6, 20_000);
      const at = await waitFor(textPoint, `"${TEXT}" on the slide`);
      await doubleClick(at.x, at.y, main);
      const float = await waitFor(() => inView("slide-format-bar"), "the bar over the text", 5000);
      await sleep(300);
      await frames(3);
      const box = float.getBoundingClientRect();
      s.check(box.left >= 0 && box.right <= innerWidth && box.bottom <= innerHeight, `the bar is at ${Math.round(box.left)} to ${Math.round(box.right)} of ${innerWidth}`);
      const r = await barReach(byTestId("office-format-bar", float)!);
      s.check(r.lost.length === 0, `out of reach: ${r.lost.join(", ") || "none"}`);
      s.check(r.inline.length + r.folded.length >= 14, `${r.inline.length + r.folded.length} controls`);
      await s.shot();
    });
  },
};
export default scenario;
