/**
 * Ten minutes of mixed typing on the 30-page report (`perf-docx-21`): words,
 * Enter, Backspace and a click to another paragraph every 30 s, with thinking pauses. Per minute:
 * key → first paint, last key → relaid page, canvases and DOM nodes in the viewer. The limit is
 * that the last minute's p95 stays within twice the first minute's. Process memory (WebKit has no
 * JS heap readout) is sampled from outside by the runner's shell while this runs.
 */
import { sleep, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import type { Harness } from "../harness";
import { nextPaint, r1 } from "../officePerf";
import { clickText, paraIndex, wordReady, wordView } from "../word";
import { fireChar, fireKey, fmtStat, shownWhen, stat, traceIpc, viewPainted, type Stat } from "../wordFeel";
import { reveal, settled } from "../wordHunt";
import type { Scenario } from "../scenario";

const MINUTES = 10;
const FILE = "desk/Soak-30p.docx";
const TEXT = Array.from("Biên bản họp giao ban tuần, các phòng báo cáo tiến độ và đề xuất. ");

const scenario: Scenario = {
  ref: "w-hunt3-soak",
  title: "Word feel: ten minutes of mixed typing (soak)",
  async run(h: Harness) {
    h.stepDeadlineMs = (MINUTES + 5) * 60_000;
    const ok = await h.step("h3s-0", "Open the 30-page report", "The document opens laid out.", async () => {
      await projectWith(h, "Word Hunt 3 Soak", [["perf-docx-21", FILE]]);
      traceIpc();
      await openFromTree(FILE);
      await wordReady(60_000);
      await waitFor(() => !wordView().layout.value?.partial, "whole layout", 60_000);
      await settled();
    });
    if (!ok) return;
    await h.step("h3s-1", `Mixed typing for ${MINUTES} minutes`, "Per minute key → paint and last key → relaid page; the last minute's p95 ≤ 2× the first minute's, for both.", async (s) => {
      const v = wordView();
      const minutes: Array<{ keys: Stat; finals: Stat; canvases: number; nodes: number; undo: number }> = [];
      const t00 = performance.now();
      let ci = 0;
      let place = 0;
      let lastMove = 0;
      for (let m = 0; m < MINUTES; m++) {
        const keys: number[] = [];
        const finals: number[] = [];
        const tEnd = t00 + (m + 1) * 60_000;
        while (performance.now() < tEnd - 3000) {
          if (performance.now() - lastMove > 30_000) {
            const p = paraIndex(`Mục ${2 + (place % 19)}, đoạn ${1 + (place % 6)}:`);
            place++;
            await reveal(p);
            await clickText(p, 10);
            lastMove = performance.now();
          }
          let tLast = 0;
          for (let i = 0; i < 25; i++) {
            const r = (ci + i) % 25;
            const t0 = performance.now();
            if (r === 24) fireKey("Enter");
            else if (r === 12) fireKey("Backspace");
            else fireChar(TEXT[ci++ % TEXT.length]);
            tLast = t0;
            const ms = r1((await nextPaint()) - t0);
            keys.push(ms);
            await sleep(Math.max(0, 100 - ms));
          }
          try {
            finals.push(await shownWhen(() => !v.editor.saving.value && !v.el.querySelector('svg[data-patch="true"]') && viewPainted(), "relaid", tLast, 15_000));
          } catch {
            finals.push(NaN);
          }
          await sleep(1500);
        }
        const row = { keys: stat(keys), finals: stat(finals.filter(Number.isFinite)), canvases: v.el.querySelectorAll("canvas").length, nodes: v.el.querySelectorAll("*").length, undo: v.editor.undoStack.value.length };
        minutes.push(row);
        s.note(`[minute ${m + 1}] key → paint ${fmtStat(row.keys)}; last key → relaid ${fmtStat(row.finals)}; ${row.canvases} canvases, ${row.nodes} DOM nodes, ${row.undo} undo steps`);
        await sleep(Math.max(0, tEnd - performance.now()));
      }
      h.metrics = { minutes };
      const [a, z] = [minutes[0], minutes[minutes.length - 1]];
      s.check(z.keys.p95 <= Math.max(2 * a.keys.p95, 16), `key → paint p95 minute 1 ${a.keys.p95} ms → minute ${MINUTES} ${z.keys.p95} ms (≤ 2×)`);
      s.check(z.finals.p95 <= 2 * a.finals.p95, `last key → relaid p95 minute 1 ${a.finals.p95} ms → minute ${MINUTES} ${z.finals.p95} ms (≤ 2×)`);
      await settled();
      await s.shot();
    });
  },
};

export default scenario;
