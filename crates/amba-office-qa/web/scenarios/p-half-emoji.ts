/**
 * Text with half an emoji on a slide (`deck-pptx`: slide 1 has the title "Slide QA số 1"). A call
 * with such a half is refused as a whole, so before, nothing was saved and trying again did not
 * help. The text is written without the half; the file is read to see it.
 */
import type { PptxSlideLayout } from "amba-office-vue/slides";
import { sleep, waitFor } from "../dom";
import { officeVerify, openFromTree, projectWith } from "../files";
import { HALF, putHalf } from "../halfChar";
import type { Harness } from "../harness";
import { hostCan, type QaDocument } from "../host";
import type { Scenario } from "../scenario";
import { fileSlides, inView, stripShows, viewer, viewTestId } from "../slides";

const FILE = "desk/Nua chu.pptx";
const TITLE = "Slide QA số 1";

function pointer(type: string, x: number, y: number, target: EventTarget) {
  const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") ? 1 : 0, pointerId: 1, pointerType: "mouse", isPrimary: true };
  target.dispatchEvent(new (type.startsWith("pointer") ? PointerEvent : MouseEvent)(type, init));
}

const scenario: Scenario = {
  ref: "p-half-emoji",
  title: "Half an emoji on a slide",
  async run(h: Harness) {
    const p = await projectWith(h, "Half emoji slide QA", [["deck-pptx", FILE]]);
    const abs = p.abs(FILE);
    const file: QaDocument = { projectId: p.project.id, path: FILE };

    await h.step("ph-1", "The title of a slide", "The title of slide 1 is typed over with \"Slide QA số 1 😀 xong\" and half an emoji in it: the file has it without the half.", async (s) => {
      await openFromTree(FILE);
      const slides = (await fileSlides(abs)).length;
      await stripShows(slides);
      const l = (await hostCan("slideLayout")(file)) as PptxSlideLayout;
      const t = l.texts.find((x) => x.slide === 0 && x.shapePara === 0 && x.text.normalize("NFC").includes(TITLE));
      s.must(!!t, `slide 1 has the title "${TITLE}"`);
      const main = await viewTestId("slides-main");
      const r = main.getBoundingClientRect();
      const k = r.width / l.width;
      const [x, y] = [r.left + (t!.rect.x + Math.min(t!.rect.w / 4, 40)) * k, r.top + (t!.rect.y + t!.rect.h / 2) * k];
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
      const box = (await waitFor(() => inView("slide-typing-input"), "the typing box", 5000)) as HTMLTextAreaElement;
      putHalf(box, `${TITLE} ${HALF}😀 xong`);
      const want = `${TITLE} 😀 xong`;
      const text = async () => (await fileSlides(abs))[0].text.normalize("NFC");
      await waitFor(async () => (await text()).includes(want), "the title in the file", 15_000).catch(() => false);
      const now = await text();
      s.check(now.includes(want), `slide 1 in the file: ${now}`);
      s.check(!!viewer() && !inView("slides-held"), "no bar of a text that is not saved");
      const v = await officeVerify(abs);
      s.check(!v.problems.length, `the Office verifier passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
      await s.shot("half-title");
    });
  },
};

export default scenario;
