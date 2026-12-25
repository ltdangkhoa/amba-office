/**
 * Create Table (⌘T and Insert ▸ Table…), Header Row off / on, Resize Table and
 * Convert to Range, against the real app on the synthetic `table-design-xlsx` (`Plain`: no
 * table, A1:C5 with the headers Item / Qty / Price over Qty 1..4).
 *
 * The steps build on each other (Table1 is created first, a `=SUM(Table1[Qty])` in F1 follows
 * every change); the last step undoes all their writes with ⌘Z and compares the file's bytes
 * with how the first step found them.
 */
import { clickCell, dragCells, grid, gridKey, version } from "../grid";
import { click, sleep, testId, waitFor } from "../dom";
import { answerDialog } from "../dialog";
import { fileBytes, openFromTree, projectWith, sameBytes } from "../files";
import type { Harness } from "../harness";
import { typeCell } from "../xls";
import { BOOK, cellMenu, formulaOf, isOff, menuAt, menuWrite, promptFields, rect, setCheck, setField, show, shows, tableIs, tablesOn, text, undoAll, wrote } from "../tables";
import type { Scenario } from "../scenario";

const FILE = "desk/TableDesign.xlsx";
const S = "Plain";
const PART = "xl/worksheets/sheet2.xml";

const tabOf = (name: string) => Array.from(document.querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]')).find((t) => t.dataset.sheet === name || t.textContent?.trim() === name) ?? null;

const IDS: Array<[string, string]> = [
  ["td-header", "Tắt / bật dòng tiêu đề"],
  ["td-resize", "Đổi kích thước bảng"],
  ["td-convert", "Chuyển thành vùng thường"],
  ["td-undo", "⌘Z từng bước"],
  ["td-menu", "Chèn > Bảng… từ menu"],
];

const scenario: Scenario = {
  ref: "x-table-design-2",
  title: "Create table (⌘T, My table has headers), header row off/on, resize table, convert to range; one ⌘Z each",
  async run(h: Harness) {
    const p = await projectWith(h, "Table design QA", [["table-design-xlsx", FILE]]);
    BOOK.projectId = p.project.id;
    BOOK.file = FILE;
    BOOK.abs = p.abs(FILE);
    let before = new Uint8Array();

    const created = await h.step(
      "td-create",
      "Tạo bảng bằng ⌘T",
      "Sheet Plain: chọn A1:C5, ⌘T: hộp thoại hiện A1:C5 và 'Bảng có dòng tiêu đề' đã tích. OK: bảng Table1 A1:C5 có nút lọc. Gõ =SUM(Table1[Qty]) vào F1: 10.",
      async (s) => {
        await openFromTree(FILE);
        await testId("canvas-sheet-viewer", document, 20_000);
        await waitFor(() => (version() ? true : null), "the sheet layout", 20_000);
        const tab = await waitFor(() => tabOf(S), "the Plain tab", 20_000);
        click(tab);
        await waitFor(() => grid().sheet?.() === S || null, "the Plain sheet", 20_000);
        await sleep(500);
        before = await fileBytes(BOOK.abs);
        await dragCells(0, 0, 4, 2);
        await gridKey("t", { meta: true });
        const f = await promptFields("the Create Table dialog");
        s.check(f.input.value === "A1:C5", `the range reads ${f.input.value}`);
        s.must(!!f.check, "the dialog has the headers check box");
        s.check(!!f.check?.checked, "'My table has headers' starts checked (the first row is text)");
        await s.shot("create-dialog");
        await wrote("create Table1", () => answerDialog("confirm"));
        const t = await tableIs("Table1", S, rect(0, 0, 4, 2));
        s.must(!!t, `Table1 is on A1:C5 (${show(t?.range)})`);
        s.check(!!t?.autoFilter, "Table1 shows its filter buttons");
        s.check(t?.columns?.join("/") === "Item/Qty/Price", `its columns: ${t?.columns?.join("/")}`);
        await typeCell(0, 5, "=SUM(Table1[Qty])");
        s.check((await shows(S, 0, 5, "10")) === "10", `F1 shows ${await text(S, 0, 5)}`);
        await s.shot("created");
      },
    );
    if (!created) {
      for (const [id, short] of IDS) h.skip(id, short, "", "skipped: step td-create failed");
      return;
    }

    await h.step(
      "td-header",
      "Tắt / bật dòng tiêu đề",
      "Thiết kế bảng > Dòng tiêu đề tắt: dòng 1 trống, bảng là A2:C5, F1 vẫn 10. Bật lại: tên cột trở về dòng 1.",
      async (s) => {
        await clickCell(1, 1);
        await menuWrite(1, 1, "table-opt-header");
        const off = await tableIs("Table1", S, rect(1, 0, 4, 2));
        s.check(!!off && off.headerRows === 0, `Table1 is A2:C5 without a header (${show(off?.range)})`);
        s.check((await shows(S, 0, 0, "")) === "" && (await text(S, 0, 1)) === "", `row 1 is empty (${await text(S, 0, 0)} / ${await text(S, 0, 1)})`);
        s.check((await shows(S, 0, 5, "10")) === "10", `F1 keeps 10 (${await text(S, 0, 5)})`);
        await s.shot("header-off");
        await menuWrite(1, 1, "table-opt-header");
        const on = await tableIs("Table1", S, rect(0, 0, 4, 2));
        s.check(!!on && on.headerRows === 1, `Table1 is A1:C5 with its header (${show(on?.range)})`);
        s.check((await shows(S, 0, 1, "Qty")) === "Qty", `B1 reads ${await text(S, 0, 1)}`);
      },
    );

    await h.step(
      "td-resize",
      "Đổi kích thước bảng",
      "Thiết kế bảng > Đổi kích thước bảng…: ô nhập sẵn A1:C5; gõ A1:D8, OK: bảng có 4 cột, D1 = Column1, F1 vẫn 10.",
      async (s) => {
        await cellMenu(1, 1, "table-resize");
        const f = await promptFields("the Resize Table dialog");
        s.check(f.input.value === "A1:C5", `the range starts as ${f.input.value}`);
        await setField(f.input, "A1:D8");
        await wrote("resize Table1", () => answerDialog("confirm"));
        const t = await tableIs("Table1", S, rect(0, 0, 7, 3));
        s.check(!!t, `Table1 is A1:D8 (${show(t?.range)})`);
        s.check(t?.columns?.length === 4, `4 columns: ${t?.columns?.join("/")}`);
        s.check((await shows(S, 0, 3, "Column1")) === "Column1", `D1 reads ${await text(S, 0, 3)}`);
        s.check((await shows(S, 0, 5, "10")) === "10", `F1 keeps 10 (${await text(S, 0, 5)})`);
        await s.shot("resized");
      },
    );

    await h.step(
      "td-convert",
      "Chuyển thành vùng thường",
      "Thiết kế bảng > Chuyển thành vùng thường…: hỏi trước; Hủy không ghi gì. Đồng ý: sheet không còn bảng, F1 thành SUM($B$2:$B$8), vẫn 10.",
      async (s) => {
        const mid = await fileBytes(BOOK.abs);
        await cellMenu(1, 1, "table-convert");
        await promptOrConfirm();
        await answerDialog("cancel");
        await sleep(400);
        s.check(sameBytes(await fileBytes(BOOK.abs), mid) && (await tablesOn(S)).length === 1, "Cancel keeps the table");
        await cellMenu(1, 1, "table-convert");
        await promptOrConfirm();
        await wrote("convert Table1", () => answerDialog("confirm"));
        const gone = await waitFor(async () => ((await tablesOn(S)).length === 0 ? true : null), "no table on Plain", 8000).catch(() => false);
        s.check(gone === true, `no table is left (${(await tablesOn(S)).map((t) => t.name).join(", ")})`);
        s.check((await formulaOf("F1", PART)) === "SUM($B$2:$B$8)", `F1 reads ${await formulaOf("F1", PART)}`);
        s.check((await shows(S, 0, 5, "10")) === "10", `F1 keeps 10 (${await text(S, 0, 5)})`);
        await s.shot("converted");
      },
    );

    await h.step(
      "td-undo",
      "⌘Z từng bước",
      "⌘Z sáu lần (chuyển, đổi kích thước, bật và tắt tiêu đề, công thức F1, tạo bảng): bảng trở lại từng bước, cuối cùng file giống hệt lúc đầu.",
      async (s) => {
        await clickCell(10, 8);
        await wrote("⌘Z the convert", () => gridKey("z", { meta: true }));
        const t = await tableIs("Table1", S, rect(0, 0, 7, 3));
        s.check(!!t, `one ⌘Z brings Table1 back on A1:D8 (${show(t?.range)})`);
        await wrote("⌘Z the resize", () => gridKey("z", { meta: true }));
        const r = await tableIs("Table1", S, rect(0, 0, 4, 2));
        s.check(!!r, `a second ⌘Z: A1:C5 again (${show(r?.range)})`);
        await undoAll(s, 4, before);
        s.check((await tablesOn(S)).length === 0, "no table after the last ⌘Z");
      },
    );

    await h.step(
      "td-menu",
      "Chèn > Bảng… từ menu",
      "Chuột phải B3 (chưa có bảng): Chèn > Bảng… (⌘T) mở cùng hộp thoại với A1:C5 (vùng quanh ô); bỏ tích tiêu đề rồi Hủy: không ghi gì. Trong một bảng thì không có mục này.",
      async (s) => {
        const mid = await fileBytes(BOOK.abs);
        await clickCell(2, 1);
        const item = await menuAt(2, 1, "table-create");
        s.check(!isOff(item), "Insert ▸ Table… is on");
        s.check(item.textContent?.includes("⌘T") ?? false, `it shows its key (${item.textContent?.trim()})`);
        click(item);
        const f = await promptFields("the Create Table dialog");
        s.check(f.input.value === "A1:C5", `the block around B3: ${f.input.value}`);
        if (f.check) await setCheck(f.check, false);
        await answerDialog("cancel");
        await sleep(400);
        s.check(sameBytes(await fileBytes(BOOK.abs), mid), "Cancel writes nothing");
      },
    );
  },
};

/** Waits for the Convert to Range question. */
async function promptOrConfirm() {
  await waitFor(() => document.querySelector('[data-testid="confirm-dialog"][data-kind="confirm"]'), "the Convert to Range question", 6000);
}

export default scenario;
