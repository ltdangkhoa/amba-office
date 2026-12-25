/**
 * Tables, lists and headers of a legacy Word 97–2003 `.doc` are edited in the page view
 * and saved back as `.doc`. The synthetic document of `amba_office::doc::test_writer::tables_doc`
 * (a three-row table, two lists, a field, two sections, a header and a footer) opens from the
 * tree; the person types in a table cell, adds a row, inserts a 2×2 table, bullets a paragraph,
 * numbers two paragraphs and edits the header. After every write the file is still a compound
 * file with a `WordDocument` stream and the page view, reloaded from the file, shows the change;
 * ⌘Z walks back to the original bytes. Inserting a footnote is still refused with the notice.
 */
import { byTestId, click, frames, testId, waitFor } from "../dom";
import { menuItem } from "../cellMenu";
import { pickControl, pressControl } from "../grid";
import { fileBytes, openFromTree, projectWith, sameBytes } from "../files";
import type { Harness } from "../harness";
import { clickText, notice, noNotice, paraIndex, paraText, placePoint, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import { linesWithLabels } from "../wordLabels";
import type { Scenario } from "../scenario";

const DOC = "desk/Bang bieu cu.doc";
const CFB = [0xd0, 0xcf, 0x11, 0xe0];
const isCfb = (b: Uint8Array) => CFB.every((v, i) => b[i] === v);
/** "WordDocument" as UTF-16LE, the name of the main stream in the directory. */
const WORD_DOCUMENT = Array.from("WordDocument").flatMap((c) => [c.charCodeAt(0), 0]);
function hasWordDocument(b: Uint8Array): boolean {
  outer: for (let i = 0; i + WORD_DOCUMENT.length <= b.length; i++) {
    for (let k = 0; k < WORD_DOCUMENT.length; k++) if (b[i + k] !== WORD_DOCUMENT[k]) continue outer;
    return true;
  }
  return false;
}

/** Every painted line of every page, a list item with its label. */
function allLines(): string[] {
  const n = wordView().layout.value?.pageCount ?? 0;
  const out: string[] = [];
  for (let p = 0; p < n; p++) out.push(...linesWithLabels(p));
  return out;
}

/** A right click at character `offset` of `paragraph` and the menu item `id`. */
async function menuPick(paragraph: number, offset: number, id: string): Promise<void> {
  const p = await placePoint(paragraph, offset);
  const page = wordView().el.querySelector<HTMLElement>(`.wpv-page[data-page="${p.page}"]`)!;
  page.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 2, buttons: 2 }));
  await waitFor(() => document.querySelector('[role="menu"]'), "the right-click menu", 5000);
  await frames(3);
  click(await menuItem(id));
  await frames(3);
}

const paragraphs = () => wordView().layout.value!.paragraphCount;

const STEPS: Array<[string, string]> = [
  ["wdt-2", "Gõ trong ô bảng"],
  ["wdt-3", "Thêm hàng"],
  ["wdt-4", "Chèn bảng 2×2"],
  ["wdt-5", "Gạch đầu dòng"],
  ["wdt-6", "Đánh số hai đoạn"],
  ["wdt-7", "Sửa đầu trang"],
  ["wdt-8", "⌘Z về file gốc"],
  ["wdt-9", "Chèn chú thích bị từ chối"],
];

const scenario: Scenario = {
  ref: "w-doc-tables-lists",
  title: "Legacy .doc tables, lists and headers are edited in the page view and saved back as .doc",
  async run(h: Harness) {
    const p = await projectWith(h, "Doc Tables QA", [["bin-doc-tables", DOC]]);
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
    const stillDoc = (b: Uint8Array) => isCfb(b) && hasWordDocument(b);

    const ok = await h.step("wdt-1", "Mở .doc có bảng", "Bấm \"Bang bieu cu.doc\" trong cây file: file mở thành trang Word có bảng, danh sách và đầu trang; file là compound file có luồng WordDocument.", async (s) => {
      await openFromTree(DOC);
      await wordReady();
      const b = await fileBytes(abs);
      s.check(stillDoc(b), "a compound file with a WordDocument stream");
      s.check(paraIndex("120") >= 0, "the table cell 120 is on the page");
      states.push({ bytes: b, what: "original" });
    });
    if (!ok) {
      for (const [id, short] of STEPS) h.skip(id, short, "", "skipped: step wdt-1 failed");
      return;
    }

    await h.step("wdt-2", "Gõ trong ô bảng", "Bấm cuối ô \"120\" và gõ \"5\": file vẫn là .doc, đọc lại ô ghi \"1205\".", async (s) => {
      await clickText(paraIndex("120"), 3);
      await typeText("5");
      const b = await written("type in a cell");
      s.check(stillDoc(b), "still a .doc");
      s.check(paraText(paraIndex("1205")).normalize("NFC").trim() === "1205", `cell: ${paraText(paraIndex("120"))}`);
    });

    await h.step("wdt-3", "Thêm hàng", "Bấm vào ô \"Bán hàng\", chọn Bảng › Thêm hàng dưới: file vẫn là .doc, đọc lại bảng có thêm một hàng (ba ô).", async (s) => {
      const n = paragraphs();
      await clickText(paraIndex("Bán hàng"), 2);
      await pickControl("table", "rowBelow");
      const b = await written("add a row");
      s.check(stillDoc(b), "still a .doc");
      s.check(paragraphs() === n + 3, `paragraphs ${n} → ${paragraphs()}`);
    });

    await h.step("wdt-4", "Chèn bảng 2×2", "Bấm cuối đoạn \"Kết thúc.\", mở nút Chèn bảng và chọn 2 × 2: file vẫn là .doc, đọc lại có bảng mới bốn ô sau đoạn đó.", async (s) => {
      const n = paragraphs();
      await clickText(paraIndex("Kết thúc."), "Kết thúc.".length);
      await pressControl("insertTable");
      await testId("fb-grid", document, 5000);
      click(await testId("fb-grid-2x2", document, 3000));
      const b = await written("insert a table");
      s.check(stillDoc(b), "still a .doc");
      s.check(paragraphs() >= n + 4, `paragraphs ${n} → ${paragraphs()}`);
    });

    await h.step("wdt-5", "Gạch đầu dòng", "Bấm vào đoạn \"Chi tiết\" và bấm nút gạch đầu dòng: file vẫn là .doc, đọc lại đoạn có dấu đầu dòng.", async (s) => {
      const before = allLines().find((l) => l.includes("Chi tiết")) ?? "";
      await clickText(paraIndex("Chi tiết"), 2);
      await pressControl("bullets");
      const b = await written("bullets");
      s.check(stillDoc(b), "still a .doc");
      const line = allLines().find((l) => l.includes("Chi tiết")) ?? "";
      s.check(line !== before && /[•◦▪]/.test(line), `line: ${before} → ${line}`);
    });

    await h.step("wdt-6", "Đánh số hai đoạn", "Chọn từ đầu \"Doanh thu\" đến \"Tóm tắt\" và bấm nút đánh số: file vẫn là .doc, đọc lại hai đoạn được đánh số.", async (s) => {
      const i = paraIndex("Doanh thu");
      await clickText(i, 0);
      await clickText(paraIndex("Tóm tắt"), 2, true);
      await pressControl("numbering");
      const b = await written("numbering");
      s.check(stillDoc(b), "still a .doc");
      const lines = allLines();
      const a = lines.find((l) => l.includes("Doanh thu")) ?? "";
      const t = lines.find((l) => l.includes("Tóm tắt")) ?? "";
      s.check(/\d[.)]/.test(a) && /\d[.)]/.test(t), `lines: ${a} | ${t}`);
    });

    await h.step("wdt-7", "Sửa đầu trang", "Nhấp đúp vào dải đầu trang trang 1, bấm cuối \"Đầu trang báo cáo\" và gõ \" 2026\": file vẫn là .doc, đọc lại đầu trang ghi \"Đầu trang báo cáo 2026\".", async (s) => {
      const v = wordView();
      const page = v.el.querySelector<HTMLElement>('.wpv-page[data-page="0"]')!;
      const r = page.getBoundingClientRect();
      const k = v.scale.value;
      page.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true, composed: true, button: 0, clientX: r.left + 150 * k, clientY: r.top + 40 * k }));
      await wordIdle();
      const i = await waitFor(() => (paraIndex("Đầu trang báo cáo") >= 0 ? paraIndex("Đầu trang báo cáo") : null), "the header paragraph", 10_000);
      await clickText(i, "Đầu trang báo cáo".length);
      await typeText(" 2026");
      const b = await written("header");
      s.check(stillDoc(b), "still a .doc");
      s.check(allLines().some((l) => l.includes("Đầu trang báo cáo 2026")), "the header reads Đầu trang báo cáo 2026");
    });

    await h.step("wdt-8", "⌘Z về file gốc", "Bấm ⌘Z một lần cho mỗi bước: sau mỗi lần file trở lại đúng từng byte của bước trước, cuối cùng đúng file gốc.", async (s) => {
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

    await h.step("wdt-9", "Chèn chú thích bị từ chối", "Bấm cuối đoạn \"Chi tiết\" , bấm chuột phải và chọn Chèn chú thích cuối trang: hiện thông báo chưa lưu được vào .doc kèm nút \"Lưu bản sao .docx\", file giữ nguyên từng byte.", async (s) => {
      // Leave the header (the body is dimmed while it is edited).
      await wordKey("Escape");
      await wordIdle();
      await wordReady();
      const before = await fileBytes(abs);
      const i = paraIndex("Chi tiết");
      await clickText(i, "Chi tiết".length);
      await menuPick(i, "Chi tiết".length, "insert-footnote");
      await wordIdle();
      await waitFor(() => notice().includes(".doc") || null, "the .doc notice", 10_000).catch(() => null);
      s.check(notice().includes(".docx"), `notice: ${notice()}`);
      s.check(!!byTestId("word-doc-save-copy", wordView().el), "the save-copy button is there");
      s.check(sameBytes(before, await fileBytes(abs)), "the .doc is byte-identical");
      await s.shot("doc-footnote-refused");
    });
  },
};

export default scenario;
