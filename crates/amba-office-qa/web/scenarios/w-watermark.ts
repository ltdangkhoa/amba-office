/**
 * A classic VML WordArt watermark in the Word page view, on the synthetic `watermark-docx`
 * (one page whose header holds only a silver, half transparent "CONFIDENTIAL" turned 315 degrees
 * in a 750 x 60 pt box): the page shows no solid band across its middle (no opaque silver fill in
 * the page's display list, white pixels at the left edge where the band was), and the watermark's
 * letters are drawn half transparent inside a rotation.
 */
import type { Item } from "amba-office-render";
import { frames, sleep, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import type { Harness } from "../harness";
import { wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const FILE = "desk/Watermark.docx";
const TEXT = "CONFIDENTIAL";
const BODY = "Body text under a VML WordArt watermark";
const SILVER = 0xc0c0c0;

/** The decoded display list items of page `p`. */
const itemsOf = (p: number): Item[] => (wordView().lists.value.get(p) as { items?: Item[] } | undefined)?.items ?? [];

const scenario: Scenario = {
  ref: "w-watermark",
  title: "Word VML WordArt watermark",
  async run(h: Harness) {
    const opened = await h.step("wm-1", "Open the watermark file", "The file with a WordArt watermark in its header opens in the Word page view: one page, the body text painted.", async (s) => {
      await projectWith(h, "Word Watermark QA", [["watermark-docx", FILE]]);
      await openFromTree(FILE);
      await wordReady();
      await waitFor(() => wordView().lists.value.has(0) && wordView().el.querySelector('.wpv-page[data-page="0"] .word-page')?.getAttribute("data-painted") === "true", "page 1 decoded and painted", 30_000);
      s.check(wordView().layout.value!.pageCount === 1, `one page (${wordView().layout.value!.pageCount})`);
      s.check(itemsOf(0).some((i) => i.kind === "glyphs" && i.text.includes(BODY.split(" ")[0])), "the body text is painted");
      await sleep(300);
      await s.shot();
    });
    if (!opened) {
      for (const [id, short] of [["wm-2", "No solid band"], ["wm-3", "Watermark letters"]]) h.skip(id, short, "", "skipped: step wm-1 failed");
      return;
    }

    await h.step("wm-2", "No solid band across the page", "The page has no opaque silver fill (the watermark's box is not filled), and the pixels at the left edge of the page across its middle, where the band used to be, are white.", async (s) => {
      const solid = itemsOf(0).filter((i) => (i.kind === "fillRect" || i.kind === "fillPath") && i.color >>> 8 === SILVER && (i.color & 0xff) === 0xff);
      s.check(solid.length === 0, `no opaque silver fill on page 1 (${solid.length}: ${JSON.stringify(solid.slice(0, 2)).slice(0, 200)})`);
      const page = wordView().el.querySelector<HTMLElement>('.wpv-page[data-page="0"] .word-page')!;
      // A tall page has a canvas only near the window: its middle is brought there first.
      const body = wordView().el.querySelector<HTMLElement>('[data-testid="word-pages-body"]')!;
      const high = page.getBoundingClientRect().height;
      body.scrollTop = Math.max(0, high / 2 - body.clientHeight / 2);
      await frames(3);
      const cv = page.querySelector("canvas");
      const ctx = cv?.getContext("2d");
      s.must(!!cv && !!ctx, "page 1 has a painted canvas");
      const box = cv!.getBoundingClientRect();
      const above = box.top - page.getBoundingClientRect().top;
      const dark: string[] = [];
      for (let f = 0.42; f <= 0.58; f += 0.02) {
        const y = Math.round(((high * f - above) / box.height) * cv!.height);
        s.must(y >= 0 && y < cv!.height, `the canvas has the page's height ${f.toFixed(2)}`);
        const px = ctx!.getImageData(Math.round(cv!.width * 0.02), y, 1, 1).data;
        if (Math.min(px[0], px[1], px[2]) < 240) dark.push(`${f.toFixed(2)}:${Array.from(px).join(",")}`);
      }
      s.check(dark.length === 0, `white at the page's left edge across the middle${dark.length ? ` (not white: ${dark.join(" ")})` : ""}`);
    });

    await h.step("wm-3", "The watermark letters are drawn", `"${TEXT}" is drawn in silver at half opacity, inside a rotation.`, async (s) => {
      const items = itemsOf(0);
      const run = items.find((i) => i.kind === "glyphs" && i.text.includes(TEXT));
      s.must(!!run && run.kind === "glyphs", `a glyph run "${TEXT}" on page 1`);
      if (run?.kind !== "glyphs") return;
      const alpha = run.color & 0xff;
      s.check(run.color >>> 8 === SILVER, `silver letters (${(run.color >>> 0).toString(16)})`);
      s.check(alpha >= 0x7f && alpha <= 0x81, `half opacity (alpha ${alpha.toString(16)})`);
      const at = items.indexOf(run);
      const turn = items.slice(0, at).find((i) => i.kind === "pushTransform" && Math.abs(i.transform.b) > 0.5);
      s.check(!!turn, "the letters are drawn inside a rotation");
      if (turn?.kind === "pushTransform") {
        // Equal margins: the rotation turns about the page centre (the box is wider than the page, but centred).
        const list = wordView().lists.value.get(0) as { width: number; height: number };
        const [cx, cy] = [list.width / 2, list.height / 2];
        const t = turn.transform;
        const [x, y] = [t.a * cx + t.c * cy + t.e, t.b * cx + t.d * cy + t.f];
        s.check(Math.abs(x - cx) < 1 && Math.abs(y - cy) < 1, `turned about the page centre (${x.toFixed(1)},${y.toFixed(1)} vs ${cx.toFixed(1)},${cy.toFixed(1)})`);
      }
    });
  },
};
export default scenario;
