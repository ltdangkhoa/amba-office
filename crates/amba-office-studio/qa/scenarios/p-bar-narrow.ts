/** The bar over a text on a slide, in a window narrower than the bar: every control can be pressed with the pointer. */
import { barReach } from "amba-office-qa/barReach";
import { byTestId, frames, sleep, waitFor } from "amba-office-qa/dom";
import { openFromTree, projectWith } from "amba-office-qa/files";
import { inView, stripShows, viewTestId } from "amba-office-qa/slides";
import type { Scenario } from "amba-office-qa/scenario";
import { openText } from "../deck";

const FILE = "desk/bar.pptx";

const scenario: Scenario = {
  ref: "p-bar-narrow",
  title: "The bar of a slide text in a narrow window",
  async run(h) {
    await projectWith(h, "bar", [["deck-pptx", FILE]]);
    await h.step("pbn-1", "Reach every control", "In a narrow window double-click a text on a slide and move the pointer to every control of the bar: each is on top, and its popup too.", async (s) => {
      await openFromTree(FILE);
      await viewTestId("slides-main");
      await stripShows(6, 20_000);
      await openText("Nội dung slide 1");
      const float = await waitFor(() => inView("slide-format-bar"), "the bar", 5000);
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
