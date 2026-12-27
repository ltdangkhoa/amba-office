/** Long text documents scrolled fast: what is seen is always drawn, at every zoom. */
import { frames, waitFor } from "amba-office-qa/dom";
import { openFromTree, projectWith } from "amba-office-qa/files";
import type { Scenario } from "amba-office-qa/scenario";
import { wordReady, wordView } from "amba-office-qa/word";
import { files, viewOf } from "../../src/host/files";

const FILE = "desk/long.docx";
/** CSS px the first frame of a fling moves: a quick swipe, a hard one, and faster than a hand. */
const SPEEDS = [120, 240, 400];

/** CSS px of the pages in the window at `top` that no canvas covers; `read` is whether the page's text has come. */
function bare(body: HTMLElement, top: number): { undrawn: number; unread: number } {
  const box = body.getBoundingClientRect();
  const by = top - body.scrollTop;
  let undrawn = 0;
  let unread = 0;
  for (const page of body.querySelectorAll<HTMLElement>(".wpv-page .word-page")) {
    const r = page.getBoundingClientRect();
    const from = Math.max(box.top, r.top - by);
    const to = Math.min(box.top + body.clientHeight, r.bottom - by);
    if (to - from < 1) continue;
    const canvas = page.querySelector("canvas");
    const c = canvas && canvas.height > 0 ? canvas.getBoundingClientRect() : null;
    const covered = c ? Math.max(0, Math.min(to, c.bottom - by) - Math.max(from, c.top - by)) : 0;
    if (page.dataset.painted !== "true") unread += to - from;
    else undrawn += to - from - covered;
  }
  return { undrawn: Math.round(undrawn), unread: Math.round(unread) };
}

interface Fling {
  moved: number;
  /** Frames with a strip that is not drawn, and the tallest. */
  undrawn: number;
  tallest: number;
  /** The same for a window that is one frame ahead of the page, as a trackpad's is. */
  ahead: number;
  tallestAhead: number;
  unread: number;
  slowest: number;
}

/** Scrolls as a hand's fling does: fast at first, then slower. */
async function fling(body: HTMLElement, speed: number, way: 1 | -1): Promise<Fling> {
  const out: Fling = { moved: 0, undrawn: 0, tallest: 0, ahead: 0, tallestAhead: 0, unread: 0, slowest: 0 };
  const start = body.scrollTop;
  let last = 0;
  for (let v = speed; v > 2; v *= 0.96) {
    const now = await new Promise<number>((r) => requestAnimationFrame(r));
    if (last) out.slowest = Math.max(out.slowest, Math.round(now - last));
    last = now;
    // The frame before is on the screen as it stands now.
    const seen = bare(body, body.scrollTop);
    const next = bare(body, body.scrollTop + way * v);
    if (seen.undrawn > 1) out.undrawn++;
    if (next.undrawn > 1) out.ahead++;
    if (seen.unread > 1) out.unread++;
    out.tallest = Math.max(out.tallest, seen.undrawn);
    out.tallestAhead = Math.max(out.tallestAhead, next.undrawn);
    body.scrollTop += way * v;
  }
  out.moved = Math.round(body.scrollTop - start);
  return out;
}

const scenario: Scenario = {
  ref: "word-fling",
  title: "A long text document scrolled fast is drawn wherever it is seen",
  async run(h) {
    await projectWith(h, "word-fling", [["perf-docx-60", FILE]]);
    const open = await h.step("fling-0", "A long document", "Open a document of many pages.", async (s) => {
      await openFromTree(FILE);
      await wordReady(60_000);
      await waitFor(() => (wordView().layout.value?.pages.length ?? 0) > 30, "more than 30 pages", 60_000);
      s.note(`${wordView().layout.value!.pages.length} pages, ratio ${devicePixelRatio}`);
    });
    if (!open) return;
    const id = files.find((f) => `${f.folder}/${f.name}`.endsWith(FILE))!.id;
    for (const percent of [50, 100, 200]) {
      await h.step(`fling-${percent}`, `Flings at ${percent} %`, "Scroll down and up again at three speeds: no strip of a page whose text is there stays white, neither in the frame shown nor one frame ahead of it.", async (s) => {
        viewOf(id)!.zoom.set(percent);
        await waitFor(() => viewOf(id)!.zoom.percent === percent, `the zoom of ${percent} %`, 5000);
        const body = wordView().el.querySelector<HTMLElement>('[data-testid="word-pages-body"]')!;
        for (const speed of SPEEDS) {
          for (const way of [1, -1] as const) {
            const f = await fling(body, speed, way);
            s.note(`${speed} px/frame ${way > 0 ? "down" : "up"}: ${f.moved} px; undrawn ${f.undrawn} frames (${f.tallest} px), one ahead ${f.ahead} (${f.tallestAhead} px); unread ${f.unread}; slowest frame ${f.slowest} ms`);
            s.check(f.undrawn === 0, `${speed} px/frame: every seen page is drawn`);
            if (speed < 400) s.check(f.ahead === 0, `${speed} px/frame: also one frame ahead`);
            await frames(20);
          }
        }
        await s.shot();
      });
    }
  },
};
export default scenario;
