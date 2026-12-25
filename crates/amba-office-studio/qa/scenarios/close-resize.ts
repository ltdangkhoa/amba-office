import { invoke } from "@tauri-apps/api/core";
import { drag } from "amba-office-qa/dom";
import { openFromTree, projectWith } from "amba-office-qa/files";
import { colEdgeX, grid, headerY } from "amba-office-qa/grid";
import { allowRelaunch } from "amba-office-qa/harness";
import type { Scenario } from "amba-office-qa/scenario";
import { list, sound, theEnd } from "../steps";

/** A long sheet: its write takes longer than the way of the closing window to the page. */
const FILE = "desk/long.xlsx";
const WIDER = 90;

/** The widths of the columns C and D on the screen. Neither has one of its own at first. */
const widths = () => [2, 3].map((col) => Math.round(grid().geometry.value!.cols.size(col)));

const scenario: Scenario = {
  ref: "close-resize",
  title: "The window closes while a width is written",
  async run(h) {
    if (h.config.phase !== 2) {
      const p = await projectWith(h, "resize", [["perf-long-xlsx", FILE]]);
      await openFromTree(FILE);
      const ok = await h.step("close-resize-1", "Two columns of one width", "Open a long sheet: columns C and D have the same width.", async (s) => {
        const [c, d] = widths();
        s.check(c === d, `C is ${c} and D ${d} wide`);
        await sound(s, p.abs(FILE));
      });
      if (!ok) return;
      await allowRelaunch(h);
      // Outside a step: its screenshot would give the write the time to end.
      const x = colEdgeX(2);
      await drag(grid().el, x, headerY(), x + WIDER, headerY(), 4);
      await invoke("qa_close_window", { relaunch: true });
      await theEnd();
    }

    const p = await projectWith(h, "resize", []);
    await h.step("close-resize-2", "The width was saved", "Drag the edge of column C to the right and close the window as you let go. Start the app again and open the file: C has the new width.", async (s) => {
      const names = (await list(p.abs("desk"))).join();
      s.check(names === "long.xlsx", `the folder holds: ${names}`);
      await sound(s, p.abs(FILE));
      await openFromTree(FILE);
      const [c, d] = widths();
      s.check(Math.abs(c - d - WIDER) <= 4, `C is ${c} and D ${d} wide`);
    });
  },
};
export default scenario;
