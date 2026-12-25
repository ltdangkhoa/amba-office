/**
 * CJK text in engine PDFs: Japanese (kana and kanji), Simplified Chinese and Korean
 * fall back to the installed CJK fonts instead of empty boxes (tofu).
 *
 * Fixtures (`qa_fixture`): "cjk-md" (a heading and one line per language), "cjk-docx" (the
 * same text as a Word document with `w:lang w:eastAsia="ja-JP"`), "arabic-md" (Arabic, a
 * script no installed-font list covers). Each export is driven as a person does ("Xuất PDF"
 * in the preview bar). The written PDF is checked in two ways:
 * - its structure (`qa_pdf_glyphs`): the embedded fonts on page 1 include a CJK face
 *   (Hiragino, PingFang, Apple SD Gothic Neo, …) and no shown code draws `.notdef`;
 * - its text through the app's pdf.js: every source line comes back exactly.
 * Page 1 is also opened in the app's PDF viewer for a screenshot.
 */
import { invoke } from "@tauri-apps/api/core";
import { click, waitFor } from "../dom";
import { fileExists, openFromTree, fileBytes, projectWith, squash } from "../files";
import type { Harness, StepContext } from "../harness";
import { hostCan } from "../host";
import { texts } from "../slides";
import { wordReady } from "../word";
import type { Scenario } from "../scenario";

const MD = "desk/CjkQA.md";
const MD_PDF = "desk/CjkQA.pdf";
const DOCX = "desk/CjkWord.docx";
const DOCX_PDF = "desk/CjkWord.pdf";
const AR = "desk/ArabicQA.md";
const AR_PDF = "desk/ArabicQA.pdf";
const LINES = ["日本語のテキスト：ひらがな、カタカナ、漢字。", "简体中文：你好，世界。", "한국어 텍스트: 안녕하세요."];
/** PostScript names of the CJK faces of the fallback lists (subset tag stripped). */
const CJK_FACE = /Hiragino|PingFang|AppleSDGothic|Heiti|YaHei|JhengHei|Meiryo|YuGothic|MSGothic|SimSun|Malgun|NotoSansCJK|NotoSansJP/;

interface AuditFont {
  baseFont: string;
  subtype: string;
  programLen: number;
}
interface PageGlyphs {
  fonts: AuditFont[];
  shown: number;
  notdef: string[];
}

const glyphs = (abs: string) => invoke<PageGlyphs[]>("qa_pdf_glyphs", { path: abs });

/** Elements with `data-testid` `id` on top at their own centre (each open tab keeps its preview in the page). */
const visible = (id: string) =>
  Array.from(document.querySelectorAll<HTMLElement>(`[data-testid="${id}"]`)).filter((b) => {
    const r = b.getBoundingClientRect();
    if (r.width === 0 || r.height === 0) return false;
    const top = document.elementFromPoint(r.x + r.width / 2, r.y + Math.min(r.height / 2, 8));
    return !!top && b.contains(top);
  });

/** Waits for the preview's export notice naming `rel`; its text. */
async function exportNotice(rel: string, timeout = 30_000): Promise<string> {
  const el = await waitFor(() => visible("preview-export-notice").find((n) => (n.textContent ?? "").includes(rel)) ?? null, `the export notice naming ${rel}`, timeout);
  return (el.textContent ?? "").trim();
}

/** The visible "Xuất PDF" button (earlier tabs keep their hidden preview bars in the page). */
const exportButton = () =>
  waitFor(() => visible("preview-export-pdf")[0] ?? null, "the visible Xuất PDF button", 5000);

const missingNotice = () => (visible("preview-export-missing-fonts")[0]?.textContent ?? "").trim();

/** The PDF viewer in front (an earlier file keeps its hidden viewer in the page). */
function pdfViewer(): HTMLElement | null {
  const all = Array.from(document.querySelectorAll<HTMLElement>(".pdf-document-viewer"));
  return all.reverse().find((v) => v.offsetParent !== null && v.getClientRects().length > 0) ?? null;
}

/** `agentStep`: `cjk-4`, for an app whose agent writes PDF files. */
export const cjkPdf = (agentStep?: (h: Harness) => unknown): Scenario => ({
  ref: "cjk-pdf",
  title: "CJK text in engine PDFs falls back to installed fonts",
  async run(h: Harness) {
    const p = await projectWith(h, "CJK PDF QA", [
      ["cjk-md", MD],
      ["cjk-docx", DOCX],
      ["arabic-md", AR],
    ]);

    /** Page 1 has a CJK face and no `.notdef`; every line extracts exactly. */
    async function checkPdf(s: StepContext, rel: string) {
      s.must(await fileExists(p.abs(rel)), `${rel} was written`);
      const pages = await glyphs(p.abs(rel));
      const page1 = pages[0];
      s.must(!!page1, "the PDF has a page");
      const faces = page1.fonts.map((f) => `${f.baseFont} (${f.subtype}, ${f.programLen} B)`);
      s.note(`page 1 fonts: ${faces.join("; ")}`);
      const cjk = page1.fonts.filter((f) => CJK_FACE.test(f.baseFont));
      s.check(cjk.length > 0 && cjk.every((f) => f.programLen > 0), `a CJK face is embedded on page 1 (${cjk.map((f) => f.baseFont).join(", ") || "none"})`);
      const notdef = pages.flatMap((g) => g.notdef);
      s.check(notdef.length === 0, `no shown glyph is .notdef (${page1.shown} codes on page 1${notdef.length ? `; boxes for ${JSON.stringify(notdef)}` : ""})`);
      const info = await hostCan("pdfInfo")(await fileBytes(p.abs(rel)));
      const all = squash(info.text.join(" "));
      for (const line of LINES) s.check(all.includes(squash(line)), `the text extracts exactly: "${line}"`);
    }

    await h.step("cjk-1", "Xuất PDF on a CJK .md embeds a CJK font, no boxes", "Open the Markdown file with Japanese, Chinese and Korean lines and press \"Xuất PDF\": the notice names desk/CjkQA.pdf, page 1 embeds a CJK font (Hiragino, PingFang, Apple SD Gothic Neo…), no glyph is an empty box, and there is no missing-font notice.", async (s) => {
      await openFromTree(MD);
      await waitFor(() => (document.body.textContent ?? "").includes("CJK QA"), "the Markdown preview", 20_000);
      click(await exportButton());
      const notice = await exportNotice(MD_PDF);
      s.check(texts("md_export_success", { path: MD_PDF }).includes(notice), `the notice names the PDF ("${notice}")`);
      s.check(missingNotice() === "", "no missing-font notice");
      await checkPdf(s, MD_PDF);
      await s.shot("exported");
    });

    await h.step("cjk-2", "Page 1 draws the CJK text", "Open desk/CjkQA.pdf from the file tree: the app's PDF viewer draws page 1 with the Japanese, Chinese and Korean lines (screenshot), and its text layer holds them.", async (s) => {
      await openFromTree(MD_PDF);
      const view = await waitFor(() => {
        const v = pdfViewer();
        const page = v?.querySelector<HTMLElement>(".pdf-page");
        const canvas = page?.querySelector<HTMLCanvasElement>("canvas.pdf-page-canvas");
        return canvas && canvas.width > 0 && (page?.querySelector(".textLayer")?.childElementCount ?? 0) > 0 ? v : null;
      }, "page 1 drawn with a text layer", 30_000);
      const layer = squash(view!.querySelector(".pdf-page .textLayer")?.textContent ?? "");
      for (const line of LINES) s.check(layer.includes(squash(line)), `the text layer holds "${line}"`);
      await s.shot("page 1");
    });

    await h.step("cjk-3", "Word .docx with eastAsia ja-JP exports without boxes", "Open the Word file (w:lang w:eastAsia=\"ja-JP\") in the page view and press \"Xuất PDF\": page 1 embeds a CJK font, no glyph is an empty box, and the text extracts exactly.", async (s) => {
      await openFromTree(DOCX);
      await wordReady();
      await s.shot("page view");
      click(await exportButton());
      await exportNotice(DOCX_PDF);
      s.check(missingNotice() === "", "no missing-font notice");
      await checkPdf(s, DOCX_PDF);
    });

    await agentStep?.(h);

    await h.step("cjk-5", "A script with no font shows the missing-font notice", "Export a Markdown file with Arabic (no installed-font list covers it): the PDF is written, its Arabic glyphs are boxes, the text still copies out, and a notice next to the export notice names the missing script (\"Thiếu phông cho chữ Ả Rập…\").", async (s) => {
      await openFromTree(AR);
      await waitFor(() => (document.body.textContent ?? "").includes("Arabic QA"), "the Markdown preview", 20_000);
      click(await exportButton());
      await exportNotice(AR_PDF);
      const shown = await waitFor(() => missingNotice() || null, "the missing-font notice", 10_000);
      const arabic = texts("pdf_script_arabic");
      const expected = texts("pdf_missing_fonts").map((t, i) => t.split("{scripts}").join(arabic[i]));
      s.check(expected.includes(shown), `the notice names Arabic ("${shown}")`);
      const pages = await glyphs(p.abs(AR_PDF));
      s.check(pages.flatMap((g) => g.notdef).some((t) => /[؀-ۿ]/.test(t)), "the Arabic characters are boxes in the PDF (the notice is not a false alarm)");
      const info = await hostCan("pdfInfo")(await fileBytes(p.abs(AR_PDF)));
      s.check(squash(info.text.join(" ")).includes("Xinchào"), "the Latin text extracts");
      await s.shot("missing-font notice");
    });
  },
});

export default cjkPdf();
