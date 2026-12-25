/**
 * A legacy Word 97–2003 `.doc` is edited in the Word page view and saved back as `.doc`.
 * The synthetic document of `amba_office::doc::test_writer` opens from the tree; the person types,
 * deletes a word, splits and joins a paragraph, bolds a word and centres a paragraph. After every
 * write the file is still a compound file and our reader (the page view, reloaded from the file)
 * shows the change; ⌘Z walks back, each step to the exact bytes before it, down to the original.
 * Typing in a table cell is refused with the notice and "Lưu bản sao .docx". In a document with a
 * footnote, a header and a comment, typing in the body keeps every other line of every page.
 * The same document laid out as Word writes its table stream (the header table's end marker
 * past the header story, empty header stories, smart tag state) saves back as .doc too.
 * Typing beside a table, in a bookmarked heading and in the paragraph that ends a section
 * saves back as .doc without the .docx notice.
 */
import { byTestId, click, sleep, waitFor } from "../dom";
import { control } from "../grid";
import { fileBytes, openFromTree, projectWith, sameBytes } from "../files";
import type { Harness, StepContext } from "../harness";
import type { DisplayList, GlyphRunItem } from "amba-office-render";
import { clickText, notice, noNotice, paraIndex, paraText, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const DOC = "desk/Bao cao cu.doc";
const NOTES = "desk/Ghi chu.doc";
const WORD = "desk/Ban Word.doc";
const CFB = [0xd0, 0xcf, 0x11, 0xe0];
const isCfb = (b: Uint8Array) => CFB.every((v, i) => b[i] === v);

/** Every painted line of every page. */
function allLines(): string[] {
  const n = wordView().layout.value?.pageCount ?? 0;
  const out: string[] = [];
  for (let p = 0; p < n; p++) out.push(...(wordView().textOf(p)?.lines.map((l) => l.text.normalize("NFC")) ?? []));
  return out;
}

/** Whether some glyph run with `word` on any page is bold. */
function boldRun(word: string): boolean {
  const n = wordView().layout.value?.pageCount ?? 0;
  for (let p = 0; p < n; p++) {
    const list = wordView().lists.value.get(p) as DisplayList | undefined;
    if (list?.items.some((i) => i.kind === "glyphs" && (i as GlyphRunItem).text.normalize("NFC").includes(word) && (list.fonts[(i as GlyphRunItem).font]?.weight ?? 400) >= 600)) return true;
  }
  return false;
}

const scenario: Scenario = {
  ref: "w-doc-edit-save",
  title: "Legacy .doc is edited in the page view and saved back as .doc, one undo per step",
  async run(h: Harness) {
    const p = await projectWith(h, "Doc Edit QA", [["bin-doc-pages", DOC], ["bin-doc-stories", NOTES], ["bin-doc-word-layout", WORD]]);
    const abs = p.abs(DOC);
    const states: Array<{ bytes: Uint8Array; what: string }> = [];
    /** Waits for the write of one step and checks it is still a .doc. */
    async function written(what: string): Promise<Uint8Array> {
      await wordIdle();
      const before = states[states.length - 1].bytes;
      const now = await waitFor(async () => {
        const b = await fileBytes(abs);
        return sameBytes(b, before) ? null : b;
      }, `the file to change (${what})`, 15_000);
      states.push({ bytes: now, what });
      await wordReady();
      return now;
    }
    const text = (start: string) => paraText(paraIndex(start)).normalize("NFC");

    const ok = await h.step("wde-1", "Mở .doc, sửa được", "Bấm \"Bao cao cu.doc\" trong cây file: file mở thành trang Word, dải \"Word 97–2003 (.doc)\" không còn chữ \"chỉ xem\" và có nút [?]; file là compound file.", async (s) => {
      await openFromTree(DOC);
      await wordReady();
      const banner = byTestId("word-legacy-banner", wordView().el);
      s.check(!!banner && banner.textContent!.includes("Word 97–2003 (.doc)") && !/chỉ xem/.test(banner.textContent!), `banner: ${banner?.textContent}`);
      s.check(!!byTestId("word-legacy-help", wordView().el), "the [?] tip is there");
      const b = await fileBytes(abs);
      s.check(isCfb(b), "the file is a compound file");
      states.push({ bytes: b, what: "original" });
    });
    if (!ok) {
      for (const [id, short] of [["wde-2", "Gõ chữ"], ["wde-3", "Xoá một từ"], ["wde-4", "Tách đoạn"], ["wde-5", "Nối đoạn"], ["wde-6", "In đậm một từ"], ["wde-7", "Căn giữa"], ["wde-8", "⌘Z về từng bước"], ["wde-9", "Gõ trong bảng có ô gộp kiểu cũ"], ["wde-10", "Chú thích và đầu trang giữ nguyên"], ["wde-11", "File .doc do Word lưu (đầu trang rỗng)"]]) h.skip(id, short, "", "skipped: step wde-1 failed");
      return;
    }

    await h.step("wde-2", "Gõ chữ", "Bấm sau chữ \"Doanh\" và gõ \"X\": file vẫn là .doc, đọc lại thấy \"DoanhX thu\".", async (s) => {
      await clickText(paraIndex("Doanh thu"), 5);
      await typeText("X");
      const b = await written("typing");
      s.check(isCfb(b), "still a compound file");
      s.check(text("DoanhX").startsWith("DoanhX thu"), `paragraph: ${text("DoanhX")}`);
    });

    await h.step("wde-3", "Xoá một từ", "Chọn \"Tóm \" ở đầu đoạn \"Tóm tắt\" và bấm Xoá: đọc lại đoạn chỉ còn \"tắt\".", async (s) => {
      const i = paraIndex("Tóm tắt");
      await clickText(i, 0);
      await clickText(i, 4, true);
      await wordKey("Backspace");
      const b = await written("delete a word");
      s.check(isCfb(b), "still a compound file");
      s.check(paraText(i).normalize("NFC") === "tắt", `paragraph: ${paraText(i)}`);
    });

    await h.step("wde-4", "Tách đoạn", "Bấm sau \"Phần\" trong \"Phần hai ngang\" và bấm Enter: đọc lại thấy hai đoạn \"Phần\" và \"hai ngang\".", async (s) => {
      const i = paraIndex("Phần hai ngang");
      const n = wordView().layout.value!.paragraphCount;
      await clickText(i, 4);
      await wordKey("Enter");
      const b = await written("split");
      s.check(isCfb(b), "still a compound file");
      s.check(wordView().layout.value!.paragraphCount === n + 1, "one more paragraph");
      s.check(paraText(i).normalize("NFC").trim() === "Phần" && paraText(i + 1).normalize("NFC").trim() === "hai ngang", `${paraText(i)} | ${paraText(i + 1)}`);
    });

    await h.step("wde-5", "Nối đoạn", "Bấm đầu đoạn \"hai ngang\" và bấm Xoá lùi: hai đoạn nối lại thành \"Phần hai ngang\".", async (s) => {
      const i = paraIndex("Phần") + 1;
      await clickText(i, 0);
      await wordKey("Backspace");
      const b = await written("join");
      s.check(isCfb(b), "still a compound file");
      s.check(text("Phần").replace(/\s+/g, " ") === "Phần hai ngang", `paragraph: ${text("Phần")}`);
    });

    await h.step("wde-6", "In đậm một từ", "Chọn chữ \"Kết\" trong \"Kết thúc.\" và bấm ⌘B: đọc lại chữ \"Kết\" in đậm, file vẫn là .doc.", async (s) => {
      const i = paraIndex("Kết thúc.");
      await clickText(i, 0);
      await clickText(i, 3, true);
      await wordKey("b", { meta: true });
      const b = await written("bold");
      s.check(isCfb(b), "still a compound file");
      s.check(await waitFor(() => boldRun("Kết") || null, "a bold run with Kết", 10_000).then(() => true, () => false), "Kết is bold");
    });

    await h.step("wde-7", "Căn giữa", "Bấm vào đoạn \"Kết thúc.\", mở nút căn lề trên thanh định dạng, chọn Giữa: đọc lại đoạn được căn giữa.", async (s) => {
      const i = paraIndex("Kết thúc.");
      await clickText(i, 2);
      click(await control("align"));
      await sleep(200);
      const item = byTestId("fb-align-center");
      s.check(!!item, "the centre item is there");
      if (item) click(item);
      const b = await written("centre");
      s.check(isCfb(b), "still a compound file");
      const frag = wordView().layout.value!.fragments.find((f) => f.paragraph === paraIndex("Kết thúc."));
      s.check(frag?.align === "center", `align: ${frag?.align}`);
    });

    await h.step("wde-8", "⌘Z về từng bước", "Bấm ⌘Z một lần cho mỗi bước: sau mỗi lần file trở lại đúng từng byte của bước trước, cuối cùng đúng file gốc.", async (s) => {
      for (let k = states.length - 1; k >= 1; k--) {
        await noNotice().catch(() => {});
        await wordKey("z", { meta: true });
        await wordIdle();
        const want = states[k - 1];
        const back = await waitFor(async () => {
          const b = await fileBytes(abs);
          return sameBytes(b, want.bytes) ? b : null;
        }, `the bytes before ${states[k].what}`, 15_000).then(() => true, () => false);
        s.check(back, `⌘Z restores the bytes before ${states[k].what}`);
        await wordReady();
      }
    });

    await h.step("wde-9", "Gõ trong bảng có ô gộp kiểu cũ", "Bấm sau ô \"120\" của bảng (hàng cuối gộp ô kiểu Word cũ) và gõ \"1\": file vẫn là .doc, đọc lại ô là \"1201\" và hàng \"Tổng\" vẫn gộp hai ô.", async (s) => {
      await clickText(paraIndex("120"), 3);
      await typeText("1");
      const b = await written("old merged table");
      s.check(isCfb(b), "still a compound file");
      s.check(text("1201").startsWith("1201"), `cell: ${text("1201")}`);
      s.check(!notice().includes(".docx"), `notice: ${notice()}`);
      await s.shot("doc-merged-table-typed");
    });

    /** Types `typed` at the end of the paragraph `text` of the open `file` and checks the save stays .doc. */
    async function typeAndSave(s: StepContext, file: string, text: string, typed: string) {
      await wordReady();
      const fabs = p.abs(file);
      const before = await fileBytes(fabs);
      // The paragraph whose whole text is `text` (a TOC line may start with the same words).
      const i = Array.from({ length: 400 }, (_, k) => k).find((k) => paraText(k).normalize("NFC") === text.normalize("NFC")) ?? paraIndex(text);
      await clickText(i, text.length);
      await typeText(typed);
      await wordIdle();
      const after = await waitFor(async () => {
        const b = await fileBytes(fabs);
        return sameBytes(b, before) ? null : b;
      }, "the file to change", 30_000).catch(() => null);
      await wordReady();
      s.check(!!after && isCfb(after), `saved as .doc; notice: ${notice()}`);
      s.check(!notice().includes(".docx"), `notice: ${notice()}`);
      s.check(paraText(i).normalize("NFC") === text + typed, `paragraph: ${paraText(i)}`);
    }

    await h.step("wde-12", "Gõ cạnh bảng", "Trong \"Bao cao cu.doc\", gõ \" Q\" cuối \"Chi tiết\" ngay trên bảng: file vẫn là .doc, không có thông báo lưu bản sao, các ô bảng vẫn còn.", async (s) => {
      await typeAndSave(s, DOC, "Chi tiết", " Q");
      s.check(paraIndex("120") >= 0 && paraIndex("Tổng") >= 0, "the table cells are still there");
    });

    await h.step("wde-14", "Gõ trong đoạn có ngắt phần", "Trong \"Bao cao cu.doc\", gõ \" A4\" cuối \"Hết phần một\" (đoạn kết thúc phần một): file vẫn là .doc, phần hai vẫn bắt đầu ở trang mới.", async (s) => {
      await typeAndSave(s, DOC, "Hết phần một", " A4");
      const pages = wordView().layout.value?.pageCount ?? 0;
      const last = wordView().textOf(pages - 1)?.lines.map((l) => l.text.normalize("NFC")) ?? [];
      s.check(pages >= 2 && last.some((l) => l.includes("Phần hai ngang")), `pages: ${pages}, last page: ${JSON.stringify(last)}`);
    });

    await h.step("wde-10", "Chú thích và đầu trang giữ nguyên", "Mở \"Ghi chu.doc\" (có chú thích, đầu trang, bình luận), gõ \" A\" cuối tiêu đề \"Mục lục\": file vẫn là .doc, mọi dòng khác trên các trang giữ nguyên.", async (s) => {
      await openFromTree(NOTES);
      await wordReady();
      const nabs = p.abs(NOTES);
      const before = await fileBytes(nabs);
      const lines = allLines();
      const i = paraIndex("Mục lục");
      await clickText(i, "Mục lục".length);
      await typeText(" A");
      await wordIdle();
      const after = await waitFor(async () => {
        const b = await fileBytes(nabs);
        return sameBytes(b, before) ? null : b;
      }, "the file to change", 15_000);
      await wordReady();
      s.check(isCfb(after), "still a compound file");
      s.check(paraText(i).normalize("NFC") === "Mục lục A", `heading: ${paraText(i)}`);
      const now = allLines();
      const changed = now.filter((l, k) => l !== lines[k]);
      s.check(now.length === lines.length && changed.length === 1 && changed[0].includes("Mục lục A"), `changed lines: ${JSON.stringify(changed)}`);
    });

    await h.step("wde-13", "Gõ trong đoạn có dấu trang", "Trong \"Ghi chu.doc\", gõ \" chung\" cuối tiêu đề \"Giới thiệu\" (đoạn có dấu trang _Toc1): file vẫn là .doc, không có thông báo lưu bản sao.", async (s) => {
      await typeAndSave(s, NOTES, "Giới thiệu", " chung");
    });

    await h.step("wde-11", "File .doc do Word lưu (đầu trang rỗng)", "Mở \"Ban Word.doc\" (bảng đầu trang kiểu Word: các đầu trang rỗng, mốc cuối nằm ngoài, có trạng thái thẻ thông minh), gõ \" B\" cuối \"Mục lục\": không có thông báo lưu bản sao .docx, file vẫn là .doc, đầu trang và chân trang vẫn hiện như trước.", async (s) => {
      await openFromTree(WORD);
      await wordReady();
      const wabs = p.abs(WORD);
      const before = await fileBytes(wabs);
      const lines = allLines();
      const i = paraIndex("Mục lục");
      await clickText(i, "Mục lục".length);
      await typeText(" B");
      await wordIdle();
      const after = await waitFor(async () => {
        const b = await fileBytes(wabs);
        return sameBytes(b, before) ? null : b;
      }, "the file to change", 15_000).catch(() => null);
      await wordReady();
      s.check(!!after && isCfb(after), `saved as .doc; notice: ${notice()}`);
      s.check(!notice().includes(".docx"), `notice: ${notice()}`);
      s.check(paraText(i).normalize("NFC") === "Mục lục B", `heading: ${paraText(i)}`);
      const now = allLines();
      const changed = now.filter((l, k) => l !== lines[k]);
      s.check(now.length === lines.length && changed.length === 1 && changed[0].includes("Mục lục B"), `changed lines: ${JSON.stringify(changed)}`);
    });
  },
};

export default scenario;
