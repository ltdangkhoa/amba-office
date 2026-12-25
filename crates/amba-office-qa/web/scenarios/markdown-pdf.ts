/**
 * Markdown → PDF on the office engine, on a synthetic report (`qa_fixture`
 * "report-md": headings, Vietnamese prose, a GFM table, lists, a task list, code and a missing
 * local picture).
 *
 * The export is driven from the Markdown preview as a person does (the bar's "PDF" button,
 * "Xuất PDF"); no print dialog opens. The written `desk/<stem>.pdf` is read back with the
 * app's pdf.js: page size, text, the page footer.
 */
import { click, sleep, testId, waitFor, withText } from "../dom";
import { fileBytes, fileExists, openFromTree, projectWith, sameBytes, sizeIs, squash } from "../files";
import type { Harness } from "../harness";
import { hostCan, type QaPdf } from "../host";
import { texts } from "../slides";
import type { Scenario } from "../scenario";

const MD = "desk/BaoCaoQA.md";
const PDF = "desk/BaoCaoQA.pdf";
const HEADING = "Báo cáo QA Markdown";
const EDITED = "Câu sửa chưa lưu: lợi nhuận gộp đạt mười tám phần trăm.";
const SENTENCE = "Doanh thu thuần quý ba tăng trưởng ổn định so với cùng kỳ năm trước.";

/** Waits for the preview's export notice naming `rel`; its text. */
async function exportNotice(rel: string, timeout = 30_000): Promise<string> {
  const el = await waitFor(() => {
    const n = document.querySelector<HTMLElement>('[data-testid="preview-export-notice"]');
    return n && (n.textContent ?? "").includes(rel) ? n : null;
  }, `the export notice naming ${rel}`, timeout);
  return (el.textContent ?? "").trim();
}

const scenario: Scenario = {
  ref: "markdown-pdf",
  title: "Markdown to PDF on the office engine",
  async run(h: Harness) {
    const p = await projectWith(h, "Markdown PDF QA", [["report-md", MD]]);
    const before = await fileBytes(p.abs(MD));
    let info: QaPdf | null = null;

    await h.step("md-pdf-1", "Xuất PDF on a .md writes desk/<name>.pdf with the notice", "Open a Markdown file from the file tree and press \"Xuất PDF\": no print dialog, the notice names desk/<name>.pdf and the file exists.", async (s) => {
      s.must(!(await fileExists(p.abs(PDF))), `${PDF} does not exist yet`);
      await openFromTree(MD);
      await waitFor(() => (document.body.textContent ?? "").includes(HEADING), "the Markdown preview shows the report", 20_000);
      await s.shot("preview");
      click(await testId("preview-export-pdf", document, 5000));
      const notice = await exportNotice(PDF);
      s.check(texts("md_export_success", { path: PDF }).includes(notice), `the notice names the PDF ("${notice}")`);
      s.check(await fileExists(p.abs(PDF)), `${PDF} was written`);
      info = await hostCan("pdfInfo")(await fileBytes(p.abs(PDF)));
      await s.shot();
    });

    await h.step("md-pdf-2", "The pages are A4", "The PDF's pages are A4 portrait (595×842 pt).", async (s) => {
      const pdf = info as QaPdf | null;
      s.must(!!pdf, "the PDF of md-pdf-1 exists");
      s.check(pdf!.pages >= 1, `at least one page (got ${pdf!.pages})`);
      s.check(pdf!.sizes.every((z) => sizeIs(z, 595, 842)), `every page is A4 (${pdf!.sizes.map((z) => z.map(Math.round).join("×")).join(", ")})`);
    });

    await h.step("md-pdf-3", "Heading, Vietnamese text, table and footer are real text", "The PDF's text holds the heading, a Vietnamese sentence, the table cells in order, the picture placeholder and the page footer (Trang 1/N or Page 1 of N).", async (s) => {
      const pdf = info as QaPdf | null;
      s.must(!!pdf, "the PDF of md-pdf-1 exists");
      const all = squash(pdf!.text.join(" "));
      s.check(all.includes(squash(HEADING)), `the heading "${HEADING}"`);
      s.check(all.includes(squash(SENTENCE)), "the Vietnamese sentence");
      s.check(!all.includes("#Báo"), "the Markdown is set, not printed raw");
      const cells = ["Quý", "Doanh thu", "Ghi chú", "Q1", "120", "ổn định", "Q2", "135", "tăng"].map(squash);
      let at = 0;
      let ordered = true;
      for (const c of cells) {
        const i = all.indexOf(c, at);
        if (i < 0) {
          ordered = false;
          break;
        }
        at = i + c.length;
      }
      s.check(ordered, "the table cells read header first, then each row left to right");
      s.check(all.includes(squash("Biểu đồ doanh thu")), "the missing picture shows its alt text");
      const n = pdf!.pages;
      const footer = [squash(`Trang 1/${n}`), squash(`Page 1 of ${n}`)];
      s.check(footer.some((f) => all.includes(f)), `the footer reads "Trang 1/${n}" or "Page 1 of ${n}"`);
      s.note(`page 1: "${(pdf!.text[0] ?? "").slice(0, 200)}"`);
    });

    await h.step("md-pdf-4", "The .md is unchanged", "After the export, the Markdown file is byte-identical to before.", async (s) => {
      await sleep(300);
      s.check(sameBytes(await fileBytes(p.abs(MD)), before), `${MD} is unchanged`);
    });

    await h.step("md-pdf-5", "Unsaved edits are in the PDF", "Edit the open .md in Raw Source without saving, press \"Xuất PDF\": the edit is saved first and the PDF text holds the edited sentence.", async (s) => {
      const sourceLabels = texts("md_view_source");
      const sourceBtn = await waitFor(() => sourceLabels.map((l) => withText(".preview-container button", l)).find(Boolean) ?? null, "the Raw Source switch", 5000);
      click(sourceBtn);
      const area = await waitFor(() => document.querySelector<HTMLTextAreaElement>(".preview-container textarea"), "the source editor", 5000);
      area.focus();
      area.value = `${area.value.trimEnd()}\n\n${EDITED}\n`;
      area.dispatchEvent(new Event("input", { bubbles: true }));
      const unsaved = texts("file_unsaved_changes");
      await waitFor(() => unsaved.some((u) => (document.querySelector(".preview-container")?.textContent ?? "").includes(u)), "the unsaved-changes mark", 5000);
      s.check(!new TextDecoder().decode(await fileBytes(p.abs(MD))).includes(EDITED), "the edit is not on disk before the export");
      await s.shot("edited, unsaved");
      const old = await fileBytes(p.abs(PDF));
      click(await testId("preview-export-pdf", document, 5000));
      await waitFor(async () => !sameBytes(await fileBytes(p.abs(PDF)), old), "a new PDF", 30_000);
      await exportNotice(PDF);
      const pdf = await hostCan("pdfInfo")(await fileBytes(p.abs(PDF)));
      s.check(squash(pdf.text.join(" ")).includes(squash(EDITED)), "the PDF text holds the edited sentence");
      s.check(new TextDecoder().decode(await fileBytes(p.abs(MD))).includes(EDITED), "the .md now holds the edit (saved through the normal save)");
      s.check(!unsaved.some((u) => (document.querySelector(".preview-container")?.textContent ?? "").includes(u)), "no unsaved-changes mark is left");
      await s.shot();
    });
  },
};

export default scenario;
