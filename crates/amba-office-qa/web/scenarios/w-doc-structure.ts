/**
 * A legacy Word 97–2003 `.doc` shows its structure: the stories fixture of
 * `amba_office::doc::test_writer` (a title page with its own header and footer, a TOC field, a
 * footnote, an endnote, a comment on a range, a hyperlink, a tracked insertion and deletion, a
 * table nested in a cell) opens from the tree in the Word page view. Headers, footers, notes,
 * fields, revisions and the nested table show on the pages; the agent's read gets the comment
 * and the notes.
 */
import { openFromTree, projectWith } from "../files";
import type { Harness } from "../harness";
import { wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const DOC = "desk/Ho so cu.doc";

/** Every line of painted page `p`. */
const lines = (p: number) => wordView().textOf(p)?.lines.map((l) => l.text.normalize("NFC")) ?? [];
const has = (p: number, text: string) => lines(p).some((l) => l.includes(text));

/** `readStep` is `wds-7`, for an app whose agent reads files; `abs`: the first document. */
export const docStructure = (readStep?: (h: Harness, abs: string) => Promise<unknown>): Scenario => ({
  ref: "w-doc-structure",
  title: "Legacy .doc structure: headers, notes, fields, revisions, nested table",
  async run(h: Harness) {
    const p = await projectWith(h, "Doc Structure QA", [["bin-doc-stories", DOC]]);
    const abs = p.abs(DOC);

    await h.step("wds-1", "Đầu/chân trang theo trang", "Bấm \"Ho so cu.doc\" trong cây file: file mở 2 trang. Trang 1 (trang bìa) có đầu trang \"Bìa trước\" và chân trang \"Chân bìa\"; trang 2 có đầu trang \"Đầu trang chung\" và chân trang \"Trang 2\".", async (s) => {
      await openFromTree(DOC);
      await wordReady();
      s.check(wordView().layout.value!.pageCount === 2, `page count ${wordView().layout.value!.pageCount}`);
      s.check(has(0, "Bìa trước") && has(0, "Chân bìa"), `page 1: ${lines(0).join(" | ")}`);
      s.check(!has(0, "Đầu trang chung"), "page 1 has the first-page header only");
      s.check(has(1, "Đầu trang chung") && has(1, "Trang 2"), `page 2: ${lines(1).join(" | ")}`);
      await s.shot("doc-structure-pages");
    });

    await h.step("wds-2", "Chú thích cuối trang", "Trang 2 có chú thích \"Nguồn: báo cáo nội bộ.\" nằm dưới phần thân (sau dòng \"Kết thúc\"), và số tham chiếu chú thích hiện ở dòng \"Xem chú thích\".", async (s) => {
      const l = lines(1);
      const note = l.findIndex((t) => t.includes("Nguồn: báo cáo nội bộ."));
      const end = l.findIndex((t) => t.includes("Kết thúc"));
      s.check(note > end && end >= 0, `note line ${note}, body end ${end}: ${l.join(" | ")}`);
      s.check(l.some((t) => /Xem chú thích\s*1/.test(t)), "the reference mark 1");
    });

    await h.step("wds-3", "Mục lục và trường số trang", "Trang 1 hiện kết quả mục lục \"Giới thiệu\" với số trang \"2\" (không hiện mã TOC), và viewer nhận ra 1 mục lục; chân trang 2 hiện \"Trang 2\" (không hiện mã PAGE).", async (s) => {
      const toc = lines(0).find((t) => t.includes("Giới thiệu")) ?? "";
      s.check(/Giới thiệu\s*2$/.test(toc) && !toc.includes("TOC"), `toc line: ${toc}`);
      s.check((wordView().layout.value!.tocCount ?? 0) >= 1, `tocCount ${wordView().layout.value!.tocCount}`);
      s.check(!lines(1).some((t) => t.includes("PAGE")), "no field code on page 2");
    });

    await h.step("wds-4", "Liên kết", "Dòng \"Liên kết: trang web\" hiện chữ \"trang web\" của liên kết, không hiện mã HYPERLINK.", async (s) => {
      const line = lines(1).find((t) => t.startsWith("Liên kết")) ?? "";
      s.check(line.includes("trang web") && !line.includes("HYPERLINK"), `line: ${line}`);
    });

    await h.step("wds-5", "Sửa đổi được theo dõi", "Đoạn \"Bản cũ\" có một chỗ chèn \"thêm mới\" và một chỗ xoá \"đã xoá\" của tác giả \"Minh\", hiện như sửa đổi (danh sách sửa đổi của viewer có cả hai).", async (s) => {
      const revs = wordView().layout.value!.revisions ?? [];
      s.check(revs.some((r) => r.kind === "insert" && r.author === "Minh"), `revisions: ${JSON.stringify(revs.map((r) => [r.kind, r.author]))}`);
      s.check(revs.some((r) => r.kind === "delete" && r.author === "Minh"), "a deletion by Minh");
      s.check(revs.every((r) => r.date?.startsWith("2026-11-28") ?? true), "dated 2026-11-28");
    });

    await h.step("wds-6", "Bảng lồng", "Ô đầu của bảng ngoài chứa một bảng nhỏ với \"Trong A\", \"Trong B\"; ô thứ hai có \"Ngoài\". Cả ba chữ nằm trong ô bảng, và ô của \"Trong A\" hẹp hơn ô ngoài.", async (s) => {
      const frags = wordView().layout.value!.fragments.filter((f) => f.page === 1 && f.cell);
      const of = (t: string) => frags.find((f) => f.text.includes(t));
      const [a, b, out] = [of("Trong A"), of("Trong B"), of("Ngoài")];
      s.check(!!a && !!b && !!out, `cells: ${frags.map((f) => f.text).join(" | ")}`);
      s.check(!!a && !!out && a.cell!.w < out.cell!.w, `inner ${a?.cell?.w} < outer ${out?.cell?.w}`);
    });

    await readStep?.(h, abs);
  },
});

export default docStructure();
