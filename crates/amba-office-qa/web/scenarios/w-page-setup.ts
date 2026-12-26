/**
 * Word page setup and the table of contents, on the synthetic `toc-docx` (a stale
 * table of contents, every entry reading page 99, over three headings that each start a page):
 * the pages show the fresh entries without touching the file; "Cập nhật mục lục" writes them
 * into the field result (correct pages, field code kept, Office verifier passes); the
 * "Công văn (NĐ 30/2020)" preset of "Thiết lập trang" writes margins 20/20/30/15 mm into the
 * file and the pages are laid out again with them; ⌘Z twice gives the original bytes back.
 */
import { byTestId, click, frames, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import { control, pressControl } from "../grid";
import type { Harness, StepContext } from "../harness";
import { documentXml, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const FILE = "desk/Muc luc.docx";
const HEADS = ["Giới thiệu", "Thanh toán", "Phạm vi"];

async function verified(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

async function written(abs: string, before: Uint8Array, what: string) {
  await waitFor(async () => !sameBytes(await fileBytes(abs), before), what, 10_000);
  await wordIdle();
}

/** The page labels the layout shows for the three headings (what the entries must say). */
function headingPages(): string[] {
  const l = wordView().layout.value;
  return HEADS.map((h) => {
    const hd = l?.headings.find((x) => x.text === h);
    return hd ? (l?.pages[hd.page]?.label ?? "?") : "?";
  });
}

/** The text of the TOC entry paragraphs ("Giới thiệu\t2") of `xml`, in order. */
function entryPages(xml: string): string[] {
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  const out: string[] = [];
  for (const h of HEADS) {
    for (const link of Array.from(doc.getElementsByTagNameNS("*", "hyperlink"))) {
      const ts = Array.from(link.getElementsByTagNameNS("*", "t")).map((t) => t.textContent ?? "");
      if (ts[0] === h) out.push(ts[1] ?? "");
    }
  }
  return out;
}

const scenario: Scenario = {
  ref: "w-page-setup",
  title: "Word page setup and table of contents",
  async run(h: Harness) {
    let abs = "";
    let original: Uint8Array | null = null;
    const opened = await h.step("w3ea-1", "The pages show a fresh table of contents", "The stale entries (page 99) are drawn with the real pages; the file is not touched; the Update button is in the bar.", async (s) => {
      const p = await projectWith(h, "Word TOC QA", [["toc-docx", FILE]]);
      abs = p.abs(FILE);
      original = await fileBytes(abs);
      await openFromTree(FILE);
      await wordReady();
      const l = wordView().layout.value;
      s.check((l?.tocCount ?? 0) === 1, `the layout reports one table of contents (${l?.tocCount})`);
      s.check(l?.tocFresh === true, "the pages show the fresh entries");
      const xml = await documentXml(abs);
      s.check(entryPages(xml).every((x) => x === "99"), `the file still has the stale entries (${entryPages(xml).join(",")})`);
      s.check(!!(await control("updateToc")), "the Update table of contents button is in the format bar");
      await s.shot();
    });
    if (!opened || !original) {
      for (const [id, short] of [["w3ea-2", "Update table of contents"], ["w3ea-3", "Công văn preset"], ["w3ea-4", "⌘Z twice restores the bytes"]]) h.skip(id, short, "", "skipped: step w3ea-1 failed");
      return;
    }

    await h.step("w3ea-2", "Update table of contents", "The button writes the entries into the field: correct pages, field code kept, Office verifier passes.", async (s) => {
      const before = await fileBytes(abs);
      await pressControl("updateToc");
      await written(abs, before, "the table of contents written");
      const xml = await documentXml(abs);
      const pages = headingPages();
      s.check(pages.every((x) => x !== "?"), `the layout read back from the file has the headings on pages ${pages.join(",")}`);
      s.check(JSON.stringify(entryPages(xml)) === JSON.stringify(pages), `the entries say ${entryPages(xml).join(",")}, the headings are on ${pages.join(",")}`);
      s.check(/TOC \\o "1-3" \\h \\z \\u/.test(xml), "the field code is kept");
      s.check(!xml.includes(">99<"), "no stale page number is left");
      await verified(s, abs);
      await s.shot();
    });

    await h.step("w3ea-3", "Công văn preset", "Page setup > Công văn (NĐ 30/2020) writes margins top 20, bottom 20, left 30, right 15 mm; the pages are laid out with them.", async (s) => {
      const before = await fileBytes(abs);
      await pressControl("pageSetup");
      await testId("word-page-setup", document, 5000);
      const sel = byTestId("word-page-preset") as HTMLSelectElement;
      sel.value = "congVan";
      sel.dispatchEvent(new Event("change", { bubbles: true }));
      await frames(3);
      s.check((byTestId("word-page-margin-left") as HTMLInputElement).value === "30", "the dialog shows left 30 mm");
      click(byTestId("word-page-apply")!);
      await written(abs, before, "the page setup written");
      const xml = await documentXml(abs);
      const mar = /<w:pgMar [^>]*>/.exec(xml)?.[0] ?? "";
      const tw = (k: string) => Number(new RegExp(`w:${k}="(\\d+)"`).exec(mar)?.[1] ?? 0);
      s.check(Math.abs(tw("top") - 1134) <= 1 && Math.abs(tw("bottom") - 1134) <= 1, `top and bottom 20 mm (${tw("top")}, ${tw("bottom")} twips)`);
      s.check(Math.abs(tw("left") - 1701) <= 1 && Math.abs(tw("right") - 850) <= 1, `left 30 mm and right 15 mm (${tw("left")}, ${tw("right")} twips)`);
      await waitFor(() => {
        const f = wordView().fragmentsOf(0)[0];
        return f && Math.abs(f.rect.x - 85.05) < 1.5 ? f : null;
      }, "the first page laid out with the 30 mm left margin", 10_000).catch(() => s.note("the layout did not show the new margin"));
      const x = wordView().fragmentsOf(0)[0]?.rect.x ?? 0;
      s.check(Math.abs(x - 85.05) < 1.5, `text starts at ${x.toFixed(1)} pt (30 mm = 85.0 pt)`);
      await verified(s, abs);
      await s.shot();
    });

    await h.step("w3ea-4", "⌘Z twice restores the bytes", "Two ⌘Z bring back the original file byte for byte.", async (s) => {
      await wordIdle();
      const steps = wordView().editor.undoStack.value.filter((x) => x.kind === "page" || x.kind === "toc").length;
      s.check(steps === 2, `two steps to undo (${steps})`);
      for (let k = 0; k < steps; k++) {
        const before = await fileBytes(abs);
        await wordKey("z", { meta: true });
        await written(abs, before, `⌘Z ${k + 1}`).catch(() => s.note(`⌘Z ${k + 1} wrote nothing`));
      }
      const back = await fileBytes(abs);
      s.check(sameBytes(back, original!), `the file is byte for byte the original (${back.length} vs ${original!.length} bytes)`);
      await s.shot();
    });
  },
};

export default scenario;
