/** The toolbar over the slides while a text is typed, in a window narrower than its rows: every control can be pressed with the pointer. */
import { barReach } from "amba-office-qa/barReach";
import { frames, sleep, waitFor } from "amba-office-qa/dom";
import { openFromTree, projectWith } from "amba-office-qa/files";
import { isOn, stripShows, viewTestId } from "amba-office-qa/slides";
import type { Scenario } from "amba-office-qa/scenario";
import { openText } from "../deck";

const FILE = "desk/bar.pptx";

const scenario: Scenario = {
  ref: "p-bar-narrow",
  title: "The toolbar of the slides in a narrow window",
  async run(h) {
    await projectWith(h, "bar", [["deck-pptx", FILE]]);
    await h.step("pbn-1", "Reach every control", "In a narrow window double-click a text on a slide and move the pointer to every control in every tab of the toolbar: each is on top, and its popup too.", async (s) => {
      await openFromTree(FILE);
      await viewTestId("slides-main");
      await stripShows(6, 20_000);
      await openText("Nội dung slide 1");
      await waitFor(() => isOn("fb-bold"), "the format commands to be enabled", 5000);
      const bar = await viewTestId("office-format-bar");
      await sleep(300);
      await frames(3);
      const box = bar.getBoundingClientRect();
      s.check(box.left >= 0 && box.right <= innerWidth && box.bottom <= innerHeight, `the bar is at ${Math.round(box.left)} to ${Math.round(box.right)} of ${innerWidth}`);
      const r = await barReach(bar);
      s.check(r.lost.length === 0, `out of reach: ${r.lost.join(", ") || "none"}`);
      s.check(r.inline.length + r.folded.length >= 14, `${r.inline.length + r.folded.length} controls`);
      await s.shot();
    });
  },
};
export default scenario;
