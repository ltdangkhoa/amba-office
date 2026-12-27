/**
 * One Doc-Ops revision per typing burst. On the 1-page synthetic report:
 *
 * - a slower typist (keys 250 ms apart, so every key is written at the 50 ms idle): four bursts
 *   record four revisions, the later writes of each burst move its revision on;
 * - history: type, pause, type; ⌘Z takes back the second burst, then the first, each with one
 *   revert of its revision; ⌘⇧Z writes both again;
 * - close: type and close the tab at once, also while a slow write is on its way; the file opened
 *   again right away shows every key.
 *
 * An app that writes before it exits hands in its step for that (`BurstApp.quitStep`).
 */
import { sleep, waitFor } from "../dom";
import { closeFile, openFromTree, projectWith } from "../files";
import type { Harness } from "../harness";
import { commandOf } from "../ipc";
import { hostSpans, spanSummary } from "../officePerf";
import { clickText, paraIndex, paraText, wordReady, wordView } from "../word";
import { fireChar, fireKey, traceIpc } from "../wordFeel";
import { reveal, settled } from "../wordHunt";
import type { Scenario } from "../scenario";

const FILE = "desk/Burst.docx";
const ANCHOR = "Mục 1, đoạn 2:";
const SLOW_GAP_MS = 250;

const idle = () => waitFor(() => !wordView().editor.saving.value, "writes done", 20_000);

async function typeBurst(s: string, gap: number) {
  for (const ch of s) {
    fireChar(ch);
    await sleep(gap);
  }
}

/** Writes and revisions since the last call. */
export interface BurstCounts {
  writes: number;
  revisions: number;
  /** Writes that went on in the revision of their burst. */
  amended: number;
}

/** As the spans of the host tell them. */
async function spanCounts(): Promise<BurstCounts> {
  const m = spanSummary(await hostSpans());
  return { writes: m["docx.edit"]?.n ?? 0, revisions: m["docx.edit.revision"]?.n ?? 0, amended: m["docx.edit.burst"]?.n ?? 0 };
}

/** Holds the next `command` for `ms` before it reaches the host (the IPC transport is
 * `fetch`, as in `traceIpc`); `sent` tells when it was asked for. Call `off` when done. */
function slowNextWrite(command: string, ms: number) {
  const orig = window.fetch;
  const hold = { sent: false, off: () => void (window.fetch = orig) };
  window.fetch = async (input: RequestInfo | URL, init?: RequestInit) => {
    if (!hold.sent && commandOf(input) === command) {
      hold.sent = true;
      await sleep(ms);
    }
    return orig.call(window, input, init);
  };
  return hold;
}

/** Closes the file's tab now and opens it again at once; the paragraph's text then. */
async function reopen(p: number): Promise<string> {
  await closeFile(FILE);
  await openFromTree(FILE);
  await wordReady(60_000);
  await settled();
  return paraText(p);
}

export interface BurstApp {
  /** The pause between two keys after which the editor starts a new undo step, ms. */
  pauseMs: number;
  /** The command that writes typed text; `docx_edit_paragraph` when left out. */
  editCommand?: string;
  /** For an app whose host records no spans of its writes. */
  counts?: () => Promise<BurstCounts>;
  /** `wb-quit`, for an app that asks its windows to write before it exits. */
  quitStep?: (h: Harness, at: { para: number; reopen: () => Promise<string> }) => Promise<unknown>;
}

export const burstHistory = (o: BurstApp): Scenario => ({
  ref: "w-burst-history",
  title: "Word: one history entry per typing burst",
  async run(h: Harness) {
    const counts = o.counts ?? spanCounts;
    let para = -1;
    const ok = await h.step("wb-0", "Open the report", "The 1-page synthetic report opens laid out.", async () => {
      await projectWith(h, "Word burst history", [["perf-docx-1", FILE]]);
      traceIpc();
      await openFromTree(FILE);
      await wordReady(60_000);
      await settled();
      para = paraIndex(ANCHOR);
      await reveal(para);
    });
    if (!ok) return;

    await h.step("wb-slow", "A slower typist", `Four bursts of 8 keys ${SLOW_GAP_MS} ms apart: every key is written, four revisions are recorded.`, async (s) => {
      await clickText(para, 3);
      await settled();
      await counts();
      for (let b = 0; b < 4; b++) {
        await typeBurst("abcdefgh", SLOW_GAP_MS);
        await sleep(o.pauseMs + 400);
        await idle();
      }
      await settled();
      const c = await counts();
      s.note(`writes ${c.writes}, revisions ${c.revisions}, writes joined to their burst's revision ${c.amended}`);
      s.check(c.revisions === 4, `4 bursts → ${c.revisions} revisions`);
      s.check(c.writes >= 16, `keys ${SLOW_GAP_MS} ms apart are written one by one (${c.writes} writes)`);
    });

    await h.step("wb-undo", "Type, pause, type; undo and redo each burst", "⌘Z takes back the second burst, then the first (one revert each); ⌘⇧Z writes both again.", async (s) => {
      await clickText(para, 3);
      await settled();
      const base = paraText(para);
      await counts();
      await typeBurst("XYZ", 90);
      await idle();
      await sleep(o.pauseMs + 200);
      await typeBurst("uvw", 90);
      await idle();
      await settled();
      const typed = paraText(para);
      s.check(typed !== base && typed.includes("XYZ") && typed.includes("uvw"), `both bursts written: "${typed.slice(0, 40)}"`);
      const c = await counts();
      s.check(c.revisions === 2, `2 bursts → ${c.revisions} revisions (${c.writes} writes)`);
      const undo = async (want: string, what: string) => {
        fireKey("z", { meta: true });
        await waitFor(() => paraText(para) === want, what, 10_000);
        await settled();
      };
      await undo(typed.replace("uvw", ""), "the second burst taken back");
      await undo(base, "the first burst taken back");
      s.check(paraText(para) === base, "the paragraph is as before typing");
      fireKey("z", { meta: true, shift: true });
      await waitFor(() => paraText(para).includes("XYZ"), "the first burst again", 10_000);
      await settled();
      fireKey("z", { meta: true, shift: true });
      await waitFor(() => paraText(para) === typed, "both bursts again", 10_000);
      await settled();
      s.check(paraText(para) === typed, "redo writes both bursts again");
    });

    await h.step("wb-close", "Close the tab right after typing", "The tab is closed right after the last key, and again while a slow write is on its way; the file opened again at once shows every key.", async (s) => {
      await clickText(para, 3);
      await settled();
      for (const ch of "QUICK") fireChar(ch);
      const quick = await reopen(para);
      s.check(quick.includes("QUICK"), `closed at once: "${quick.slice(0, 40)}"`);

      await reveal(para);
      await clickText(para, 3);
      await settled();
      const hold = slowNextWrite(o.editCommand ?? "docx_edit_paragraph", 1500);
      try {
        for (const ch of "SLOW") fireChar(ch);
        await waitFor(() => hold.sent, "the slow write asked for", 5000);
        for (const ch of "MORE") fireChar(ch);
        const slow = await reopen(para);
        s.check(slow.includes("SLOWMORE"), `closed during a slow write: "${slow.slice(0, 40)}"`);
        s.check(!document.querySelector("[data-sonner-toast][data-type='warning']"), "no notice of text that was not saved");
      } finally {
        hold.off();
      }
    });

    await o.quitStep?.(h, { para, reopen: () => reopen(para) });
  },
});
