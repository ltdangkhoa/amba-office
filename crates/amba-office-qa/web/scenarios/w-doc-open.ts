/**
 * A legacy Word 97–2003 `.doc` opens as real pages: the synthetic document of
 * `amba_office::doc::test_writer` (heading, bold text, a 3×3 table with a merged cell, a
 * numbered and a bulleted list, a PAGE field, a landscape second section) opens from the tree
 * in the Word page view with its banner. Typing beside the PAGE field saves into the .doc; the
 * agent's read tool gets paragraph 3. A copy whose body font no machine has draws in the serif
 * twin its font table class names. A table-of-contents entry with a long heading wraps
 * the heading once and keeps its dots and page number together at the margin. A
 * positioned table and a framed paragraph go where their position says. Table cell
 * padding makes rows taller, and a footer sits at its distance from the page bottom without
 * Word's hidden closing paragraph lifting it. Header frames without a width line up
 * right, centre and left on one line, as in Word 97 templates.
 */
import type { DisplayList, GlyphRunItem } from "amba-office-render";
import { byTestId, waitFor } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes } from "../files";
import type { Harness } from "../harness";
import { clickText, notice, paraIndex, typeText, wordReady, wordView } from "../word";
import { linesWithLabels } from "../wordLabels";
import type { Scenario } from "../scenario";

const DOC = "desk/Bao cao cu.doc";
const UNKNOWN_FONT = "desk/Font la.doc";
const TOC = "desk/Muc luc.doc";
const POSITIONED = "desk/Vi tri.doc";
const PADDED = "desk/Dem o.doc";
const FOOTER_FRAME = "desk/Chan trang khung.docx";
const HEADER_FRAMES = "desk/Dau trang khung.docx";
const GROUP = "desk/Nhom hinh.doc";

/** Every line of painted page `p`. */
const lines = (p: number) => wordView().textOf(p)?.lines.map((l) => l.text.normalize("NFC")) ?? [];

/** Glyph runs of page `p` whose text has `word`, with their font weight. */
function runsWith(p: number, word: string): Array<{ text: string; weight: number }> {
  const list = wordView().lists.value.get(p) as DisplayList | undefined;
  if (!list) return [];
  return list.items
    .filter((i): i is GlyphRunItem => i.kind === "glyphs" && i.text.normalize("NFC").includes(word))
    .map((i) => ({ text: i.text, weight: list.fonts[i.font]?.weight ?? 400 }));
}

/** `readStep` is `w-doc-5`, for an app whose agent reads files; `abs`: the first document. */
export const docOpen = (readStep?: (h: Harness, abs: string) => Promise<unknown>): Scenario => ({
  ref: "w-doc-open",
  title: "Legacy .doc opens as real Word pages (styles, table, lists)",
  async run(h: Harness) {
    const p = await projectWith(h, "Doc Pages QA", [
      ["bin-doc-pages", DOC],
      ["bin-doc-unknown-font", UNKNOWN_FONT],
      ["bin-doc-toc", TOC],
      ["bin-doc-positioned", POSITIONED],
      ["bin-doc-padded", PADDED],
      ["word-footer-frame-docx", FOOTER_FRAME],
      ["word-header-frames-docx", HEADER_FRAMES],
      ["bin-doc-group", GROUP],
    ]);
    const abs = p.abs(DOC);

    await h.step("w-doc-1", "Mở .doc thành trang thật", "Bấm \"Bao cao cu.doc\" trong cây file: file mở trong chế độ xem trang Word (không phải bản chữ thô), có 2 trang, trang 2 nằm ngang, và dải \"Word 97–2003 (.doc)\" có nút [?].", async (s) => {
      await openFromTree(DOC);
      await wordReady();
      const l = wordView().layout.value!;
      s.check(l.pageCount === 2, `page count ${l.pageCount}`);
      const page2 = l.pages[1];
      s.check(!!page2 && page2.width > page2.height, `page 2 is ${page2?.width}×${page2?.height}`);
      const banner = byTestId("word-legacy-banner", wordView().el);
      s.check(!!banner && banner.textContent!.includes("Word 97–2003 (.doc)"), `banner: ${banner?.textContent}`);
      s.check(!!byTestId("word-legacy-help", wordView().el), "the [?] tip is there");
      await s.shot("doc-pages");
    });

    await h.step("w-doc-2", "Tiêu đề, chữ đậm và ô bảng hiện đúng", "Trang 1 có tiêu đề \"Báo cáo quý\" (mục lục nhận là heading), chữ \"tăng mạnh\" in đậm, và bảng có các ô \"Mục\", \"Q1\", \"Q2\", \"Bán hàng\", \"150\", \"Tổng\", \"270\".", async (s) => {
      const l = wordView().layout.value!;
      s.check(l.headings.some((x) => x.text === "Báo cáo quý" && x.level === 1), `headings: ${l.headings.map((x) => x.text).join(" | ")}`);
      s.check(l.headings.some((x) => x.text === "Chi tiết" && x.level === 2), "heading 2 Chi tiết");
      const bold = await waitFor(() => runsWith(0, "tăng").find((r) => r.weight >= 600) ?? null, "a bold run with tăng mạnh", 10_000).catch(() => null);
      s.check(!!bold, `runs with tăng: ${JSON.stringify(runsWith(0, "tăng"))}`);
      const text = lines(0).join("\n");
      for (const cell of ["Mục", "Q1", "Q2", "Bán hàng", "150", "Tổng", "270"]) s.check(text.includes(cell), `cell ${cell} on page 1`);
      const cells = l.fragments.filter((f) => f.page === 0 && f.cell).length;
      s.check(cells >= 8, `fragments in table cells: ${cells}`);
    });

    await h.step("w-doc-3", "Nhãn danh sách đúng", "Hai mục \"Mục một\", \"Mục hai\" có nhãn \"1.\" và \"2.\"; mục \"Ghi chú\" có dấu chấm tròn \"•\". Đoạn có trường PAGE hiện \"Trang\" rồi số \"1\" (không hiện mã trường).", async (s) => {
      const text = linesWithLabels(0);
      const one = text.find((t) => t.includes("Mục một")) ?? "";
      const two = text.find((t) => t.includes("Mục hai")) ?? "";
      const note = text.find((t) => t.includes("Ghi chú")) ?? "";
      s.check(/^1\.\s*Mục một/.test(one), `line: ${one}`);
      s.check(/^2\.\s*Mục hai/.test(two), `line: ${two}`);
      s.check(/^•\s*Ghi chú/.test(note), `line: ${note}`);
      const field = text.find((t) => t.startsWith("Trang")) ?? "";
      s.check(/^Trang\s+1$/.test(field) && !field.includes("PAGE"), `field line: ${field}`);
    });

    await h.step("w-doc-4", "Gõ cạnh trường PAGE lưu vào .doc", "Bấm vào chữ \"Trang\" của đoạn có trường PAGE và gõ \"X\": chữ thành \"TrXang\", số trang \"1\" vẫn hiện, không có thông báo lỗi, dải .doc vẫn còn, và file trên đĩa vẫn là .doc (đã đổi).", async (s) => {
      const before = await fileBytes(abs);
      await clickText(paraIndex("Trang"), 2);
      await typeText("X");
      const line = await waitFor(() => lines(0).find((t) => t.startsWith("TrXang")) ?? null, "the typed line", 10_000).catch(() => null);
      s.check(!!line && /^TrXang\s+1$/.test(line), `field line: ${line ?? lines(0).join(" | ")}`);
      const after = await waitFor(async () => ((b) => (sameBytes(before, b) ? null : b))(await fileBytes(abs)), "the file to change", 10_000).catch(() => null);
      s.check(!!after && [0xd0, 0xcf, 0x11, 0xe0].every((v, i) => after[i] === v), "saved and still a .doc");
      s.check(!notice().includes(".doc"), `notice: ${notice()}`);
      s.check(!!byTestId("word-legacy-banner", wordView().el), "banner still there");
      await s.shot("doc-typing-beside-field");
    });

    await readStep?.(h, abs);

    await h.step("w-doc-6", "Phông lạ vẫn ra chữ có chân", "Mở \"Font la.doc\" (cùng nội dung, phông thân bài \"Quillon Book\" không có trên máy, bảng phông ghi là roman): chữ thân bài vẽ bằng phông có chân Liberation Serif, không rơi về Noto Sans, và file vẫn 2 trang.", async (s) => {
      await openFromTree(UNKNOWN_FONT);
      await wordReady();
      const l = wordView().layout.value!;
      s.check(l.pageCount === 2, `page count ${l.pageCount}`);
      const families = await waitFor(() => {
        const list = wordView().lists.value.get(0) as DisplayList | undefined;
        if (!list) return null;
        const runs = list.items.filter((i): i is GlyphRunItem => i.kind === "glyphs" && /[A-Za-z]/.test(i.text));
        return runs.length ? runs.map((i) => list.fonts[i.font]?.family ?? "") : null;
      }, "painted page 1", 10_000).catch(() => [] as string[]);
      s.check(families.includes("Liberation Serif"), `families: ${[...new Set(families)].join(", ")}`);
      s.check(!families.includes("Noto Sans"), `families: ${[...new Set(families)].join(", ")}`);
      await s.shot("doc-unknown-font");
    });

    await h.step("w-doc-7", "Dòng mục lục dài giữ số trang ở lề phải", "Mở \"Muc luc.doc\": dòng mục lục \"6.1.4 Threats to the delivery…\" (tiêu đề dài, thụt treo, tab phải có dấu chấm ở lề) chiếm đúng 2 dòng; dòng thứ hai có chữ cuối \"neighbours\", hàng dấu chấm và số trang \"13\" ở cuối dòng, không rơi số trang xuống dòng riêng.", async (s) => {
      await openFromTree(TOC);
      await wordReady();
      const text = await waitFor(() => (lines(0).length ? lines(0) : null), "painted page 1", 10_000).catch(() => [] as string[]);
      const first = text.findIndex((t) => t.startsWith("6.1.4"));
      const last = text.findIndex((t) => /neighbours\s+13$/.test(t));
      s.check(first >= 0 && last === first + 1, `entry lines ${first}..${last}: ${JSON.stringify(text.slice(Math.max(first, 0), Math.max(first, 0) + 3))}`);
      // The dot leader is painted as its own glyph run on the page number's line.
      const list = wordView().lists.value.get(0) as DisplayList | undefined;
      const glyphs = (list?.items ?? []).filter((i): i is GlyphRunItem => i.kind === "glyphs");
      const num = glyphs.find((g) => g.text === "13");
      const dots = glyphs.find((g) => /^\.{5,}$/.test(g.text) && !!num && Math.abs(g.y - num.y) < 0.5);
      s.check(!!dots, `dots on the page number's line: ${glyphs.filter((g) => g.text.startsWith(".")).length} dot runs`);
      s.check(!text.some((t) => t.trim() === "13"), "the page number is not alone on a line");
      await s.shot("doc-toc-entry");
    });

    await h.step("w-doc-8", "Bảng định vị và khung nằm đúng chỗ", "Mở \"Vi tri.doc\": bảng một hàng (\"Cell A\", \"Cell B\") nằm khoảng 5 cm dưới dòng \"Text after the positioned table.\", không ở đầu trang; đoạn khung \"Framed note at the right margin.\" nằm sát lề phải trang, cách mép trên khoảng 10 cm, và dòng \"The end.\" đi ngay sau dòng \"Text after…\".", async (s) => {
      await openFromTree(POSITIONED);
      await wordReady();
      const at = await waitFor(() => {
        const list = wordView().lists.value.get(0) as DisplayList | undefined;
        if (!list) return null;
        const runs = list.items.filter((i): i is GlyphRunItem => i.kind === "glyphs");
        const find = (t: string) => runs.find((r) => r.text.startsWith(t));
        const [cell, after, framed, end] = ["Cell A", "Text after", "Framed", "The end"].map(find);
        return cell && after && framed && end ? { cell, after, framed, end, width: list.width } : null;
      }, "painted page 1", 10_000).catch(() => null);
      s.check(at !== null, "page 1 shows the cell, the framed note and the text around them");
      if (at) {
        const below = at.cell.y - at.after.y;
        s.check(below > 125 && below < 160, `table ${below.toFixed(1)} pt below its paragraph`);
        s.check(at.framed.x > at.width - 150, `frame at x ${at.framed.x.toFixed(1)} of ${at.width}`);
        s.check(at.framed.y > 288 && at.framed.y < 310, `frame at y ${at.framed.y.toFixed(1)}`);
        s.check(at.end.y - at.after.y < 30, `"The end." ${(at.end.y - at.after.y).toFixed(1)} pt after`);
      }
      await s.shot("doc-positioned");
    });

    await h.step("w-doc-9", "Lề ô bảng và chân trang đúng chỗ", "Mở \"Dem o.doc\": hai hàng bảng (\"Row one\", \"Row two\") cách nhau rõ, mỗi ô có khoảng trống khoảng 10 pt trên và dưới chữ; dòng chân trang \"Footer at the bottom.\" nằm sát đáy trang (cách mép dưới khoảng 1,3 cm), không bị đẩy lên một dòng.", async (s) => {
      await openFromTree(PADDED);
      await wordReady();
      const at = await waitFor(() => {
        const list = wordView().lists.value.get(0) as DisplayList | undefined;
        if (!list) return null;
        const runs = list.items.filter((i): i is GlyphRunItem => i.kind === "glyphs");
        const find = (t: string) => runs.find((r) => r.text.startsWith(t));
        const [one, two, footer] = ["Row one", "Row two", "Footer at the bottom"].map(find);
        return one && two && footer ? { one, two, footer, height: list.height } : null;
      }, "painted page 1", 10_000).catch(() => null);
      s.check(at !== null, "page 1 shows both rows and the footer");
      if (at) {
        const pitch = at.two.y - at.one.y;
        s.check(pitch > 34 && pitch < 48, `rows ${pitch.toFixed(1)} pt apart (padding 2 × 10 pt)`);
        const bottom = at.height - 36;
        s.check(at.footer.y > bottom - 12 && at.footer.y <= bottom, `footer baseline ${at.footer.y.toFixed(1)}, footer edge ${bottom}`);
      }
      await s.shot("doc-padded");
    });

    await h.step("w-doc-12", "Khung số trang ở chân trang nằm sát mép dưới", "Mở \"Chan trang khung.docx\" (số trang PAGE trong một đoạn có khung, sau nó là một đoạn trống, kiểu Word 97): số trang \"1\" ở dòng cuối của chân trang, cách mép dưới trang khoảng 1,25 cm; chân trang chỉ cao một dòng, không đẩy số trang lên thêm một dòng.", async (s) => {
      await openFromTree(FOOTER_FRAME);
      await wordReady();
      const at = await waitFor(() => {
        const list = wordView().lists.value.get(0) as DisplayList | undefined;
        const num = list?.items.find((i): i is GlyphRunItem => i.kind === "glyphs" && i.text === "1");
        return list && num ? { num, list } : null;
      }, "painted page 1 with its page number", 10_000).catch(() => null);
      s.check(at !== null, "page 1 shows the page number");
      if (at) {
        // Footer 35.4 pt above the bottom edge; one 12 pt Arial line: baseline about 3 pt above it.
        const gap = at.list.height - at.num.y;
        s.check(gap > 35 && gap < 45, `page number baseline ${gap.toFixed(1)} pt above the page's bottom edge`);
      }
      await s.shot("doc-footer-frame");
    });

    await h.step("w-doc-13", "Ba khung ở đầu trang nằm đúng phải, giữa, trái", "Mở \"Dau trang khung.docx\" (đầu trang kiểu Word 97: ba đoạn có khung không ghi bề rộng): trên cùng một dòng, \"Version 12\" ở lề trái, số trang \"1\" ở giữa trang và \"SPEC 10.100\" sát lề phải, không chồng lên nhau ở lề trái.", async (s) => {
      await openFromTree(HEADER_FRAMES);
      await wordReady();
      const at = await waitFor(() => {
        const list = wordView().lists.value.get(0) as DisplayList | undefined;
        const run = (t: string) => list?.items.find((i): i is GlyphRunItem => i.kind === "glyphs" && i.text.startsWith(t));
        const [left, mid, right] = [run("Version"), run("1"), run("SPEC")];
        return list && left && mid && right ? { left, mid, right, width: list.width } : null;
      }, "painted page 1 with its three header frames", 10_000).catch(() => null);
      s.check(at !== null, "page 1 shows the three header frames");
      if (at) {
        // Margins 72 pt: the text runs from 72 to width - 72, its centre at width / 2.
        const centre = at.width / 2;
        s.check(Math.abs(at.left.x - 72) < 2, `"Version 12" starts at ${at.left.x.toFixed(1)} pt`);
        s.check(at.mid.x > centre - 12 && at.mid.x < centre + 6, `page number at ${at.mid.x.toFixed(1)} pt, centre ${centre.toFixed(1)}`);
        s.check(at.right.x > centre + 60, `"SPEC" starts at ${at.right.x.toFixed(1)} pt`);
        s.check(Math.abs(at.left.y - at.right.y) < 1 && Math.abs(at.mid.y - at.left.y) < 1, "all three on one line");
      }
      await s.shot("doc-header-frames");
    });

    await h.step("w-doc-16", "Nhóm hình hiện đủ từng hình", "Mở \"Nhom hinh.doc\" (một nhóm hình rộng 300 pt, cách mép trái trang 150 pt: hộp chữ ở nửa trái, ô chữ nhật đỏ ở góc dưới phải): chữ \"Hộp văn bản\" hiện trong nửa trái của nhóm (cách mép trái trang 150–300 pt) và ô đỏ được tô ở nửa phải (300–450 pt).", async (s) => {
      await openFromTree(GROUP);
      await wordReady();
      const red = (c: number) => (c >>> 8) === 0xff0000 || (c & 0xffffff) === 0xff0000;
      const at = await waitFor(() => {
        const list = wordView().lists.value.get(0) as DisplayList | undefined;
        if (!list) return null;
        const text = list.items.find((i): i is GlyphRunItem => i.kind === "glyphs" && i.text.normalize("NFC").includes("Hộp văn bản"));
        const fill = list.items.find((i) => (i.kind === "fillRect" || i.kind === "fillPath") && red(i.color));
        return text && fill ? { text, fill } : null;
      }, "painted page 1 with the group's text box and red box", 10_000).catch(() => null);
      s.check(at !== null, "page 1 shows the text box text and the red box of the group");
      if (at) {
        s.check(at.text.x > 150 && at.text.x < 300, `text box text at x ${at.text.x.toFixed(1)} pt`);
        if (at.fill.kind === "fillRect") {
          const r = at.fill.rect;
          s.check(r.x > 295 && r.x + r.w < 455, `red box from x ${r.x.toFixed(1)} to ${(r.x + r.w).toFixed(1)} pt`);
        }
      }
      await s.shot("doc-group");
    });
  },
});

export default docOpen();
