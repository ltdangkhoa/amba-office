/**
 * Typing only: the `h3-type-*` steps of `w-hunt3-perf` (last key → relaid
 * page, Enter → relaid page, caret jumps per 100 keys) on the 2, 10 and 30-page reports, without
 * the open, scroll, click, IME, format and zoom steps. A quick loop for typing-latency work;
 * `w-hunt3-perf` stays the full measurement.
 */
import { waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import type { Harness } from "../harness";
import { wordReady, wordView } from "../word";
import { traceIpc } from "../wordFeel";
import { settled } from "../wordHunt";
import { LIMIT, rows, SIZES, typingStep } from "./w-hunt3-perf";
import type { Scenario } from "../scenario";

const EDIT = (l: string) => `desk/Edit-${l}.docx`;
const sizes = SIZES.filter((z) => z.sections <= 21);

const scenario: Scenario = {
  ref: "w-hunt3-type",
  title: "Word feel: typing latency and caret jumps only",
  async run(h: Harness) {
    h.stepDeadlineMs = 600_000;
    rows.length = 0;
    const ok = await h.step("h3t-0", "Open the project", "Three synthetic reports of 2, 10 and 30 pages.", async () => {
      await projectWith(h, "Word Hunt 3 typing", sizes.map((z): [string, string] => [`perf-docx-${z.sections}`, EDIT(z.label)]));
      traceIpc();
    });
    if (!ok) return;
    for (const z of sizes) {
      const opened = await h.step(`h3t-edit-${z.label}`, `Open ${EDIT(z.label)}`, "The document opens laid out.", async () => {
        await openFromTree(EDIT(z.label));
        await wordReady(60_000);
        await waitFor(() => !wordView().layout.value?.partial, "whole layout", 60_000);
        await settled();
      });
      if (opened) await typingStep(h, z);
    }
    h.metrics = { limits: LIMIT, rows };
  },
};

export default scenario;
