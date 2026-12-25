/**
 * The table menu, calculated columns, a paste that grows a table, table names in
 * formula hints and the fill handle stopping at a table, against the real app on the synthetic
 * `parity11-xlsx` (`Menu`: `Sales` A1:C4 with Item, Qty = 1..3, Amount = `[@Qty]*2`;
 * G1 = `SUM(Sales[Qty])`, "side n" in E2:E4, "under" in A7. `Fill`: `Tot` A1:B5 with a totals
 * row, B2 = 10, "x6".."x9" in A6:A9 under it).
 *
 * Every writing step undoes its own writes with ⌘Z and compares the file's bytes with how it
 * found them, as in x-parity-2.
 */
import { byTestId, click, frames, press, sleep, testId, waitFor } from "../dom";
import { menuItem } from "../cellMenu";
import { answerDialog, waitDialog } from "../dialog";
import { fileBytes, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { cellPoint, clickCell, displayed, dragCells, grid, gridKey, sameRect, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import { typeCell } from "../xls";
import type { Scenario } from "../scenario";

const FILE = "desk/Parity11.xlsx";
type Rect = { firstRow: number; firstCol: number; lastRow: number; lastCol: number };
const rect = (firstRow: number, firstCol: number, lastRow: number, lastCol: number): Rect => ({ firstRow, firstCol, lastRow, lastCol });
const show = (r: Rect | undefined) => (r ? `${r.firstRow},${r.firstCol}→${r.lastRow},${r.lastCol}` : "none");

const CTX = { projectId: "", abs: "" };
const f = (sheet = "Menu"): SheetFile => ({ projectId: CTX.projectId, path: FILE, sheet });
const root = () => viewerRoot() as HTMLElement;
const tabOf = (name: string) => Array.from(root().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]')).find((t) => t.dataset.sheet === name || t.textContent?.trim() === name) ?? null;
const listed = (): string[] => [...document.querySelectorAll<HTMLElement>('[data-testid="formula-fn-item"]')].map((i) => i.dataset.name ?? "");

async function tableRange(name: string, sheet = "Menu"): Promise<Rect | undefined> {
  const l = await host().layout(f(sheet));
  return l.tables?.find((t) => t.name === name)?.range;
}

/** Waits until table `name` is on `want` (a second write may lag the first). */
async function tableIs(name: string, want: Rect, sheet = "Menu", timeout = 8000): Promise<Rect | undefined> {
  return waitFor(async () => {
    const r = await tableRange(name, sheet);
    return r && sameRect(r, want) ? r : null;
  }, `${name} on ${show(want)}`, timeout).catch(() => tableRange(name, sheet));
}

async function text(row: number, col: number, sheet = "Menu"): Promise<string> {
  const cells = await displayed(f(sheet), row, col, 1, 1);
  return [...cells.values()][0]?.text ?? "";
}

/** Waits until (row, col) shows `want`; gives back what it shows last. */
async function shows(row: number, col: number, want: string, sheet = "Menu", timeout = 6000): Promise<string> {
  return waitFor(async () => ((await text(row, col, sheet)) === want ? want : null), `${want} at row ${row + 1}, col ${col + 1}`, timeout).catch(() => text(row, col, sheet));
}

/** The formula the sheet XML gives cell `at` ("" without one). */
async function formulaOf(at: string, part = "xl/worksheets/sheet1.xml"): Promise<string> {
  const xml = (await zipPart(CTX.abs, part)) ?? "";
  const m = new RegExp(`<c r="${at}"[^>]*>([\\s\\S]*?)</c>`).exec(xml);
  return /<f[^>]*>([^<]*)<\/f>/.exec(m?.[1] ?? "")?.[1] ?? "";
}

async function wrote(what: string, act: () => Promise<void> | void) {
  const prev = version();
  await act();
  await settle(prev, what);
}

/** ⌘Z `n` times, each waiting for its write, then the file must be `before` byte for byte. */
async function undoAll(s: StepContext, n: number, before: Uint8Array) {
  for (let i = 0; i < n; i++) await wrote(`⌘Z #${i + 1}`, () => gridKey("z", { meta: true }));
  await sleep(300);
  s.check(sameBytes(await fileBytes(CTX.abs), before), `${n} × ⌘Z give back the file byte for byte`);
}

/** Right-clicks (row, col) and clicks the menu item `id` (inside its submenu). */
async function cellMenu(row: number, col: number, id: string) {
  const pt = cellPoint(row, col);
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: pt.x, clientY: pt.y, button: 2, buttons: 2 }));
  const item = await menuItem(id);
  if (item.hasAttribute("disabled") || item.getAttribute("aria-disabled") === "true") throw new Error(`${id} is disabled`);
  click(item);
}

/** A menu write: right-click (row, col), pick `id`, wait for the write. */
const menuWrite = (row: number, col: number, id: string) => wrote(id, () => cellMenu(row, col, id));

/** ⌘V with `text` on the clipboard: the native `paste` event the grid reads. */
function paste(textData: string) {
  const g = grid();
  g.el.focus({ preventScroll: true });
  const data = new DataTransfer();
  data.setData("text/plain", textData);
  g.el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
}

/** Types a formula and waits for the calculated column fill after it (the second write). */
async function typeAndFill(row: number, col: number, formula: string, filledAt: string, want: string) {
  await typeCell(row, col, formula);
  await waitFor(async () => ((await formulaOf(filledAt)) === want ? true : null), `${filledAt} = ${want}`, 8000).catch(() => null);
  await sleep(300);
  await frames(2);
}

async function toSheet(sheet: string) {
  const tab = await waitFor(() => tabOf(sheet), `the ${sheet} tab`, 20_000);
  if (grid().sheet?.() !== sheet) click(tab);
  await waitFor(() => grid().sheet?.() === sheet || null, `the ${sheet} sheet`, 20_000);
  await frames(4);
  await sleep(300);
}

/** Opens the cell editor on (row, col) with `first` typed; the editor. */
async function openEditor(row: number, col: number, first: string): Promise<HTMLTextAreaElement> {
  await clickCell(row, col);
  press(first, {}, grid().el);
  return (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
}

/** Sets the editor's whole text as typing would (caret at the end). */
async function setText(ed: HTMLTextAreaElement, value: string) {
  ed.focus();
  ed.value = value;
  ed.setSelectionRange(value.length, value.length);
  ed.dispatchEvent(new Event("input", { bubbles: true }));
  await sleep(150);
}

const IDS: Array<[string, string]> = [
  ["tm-calc-exc", "Ngoại lệ cột tính toán"],
  ["tm-rows", "Chèn dòng bảng"],
  ["tm-rows-del", "Xóa dòng bảng"],
  ["tm-cols", "Chèn và xóa cột bảng"],
  ["tm-paste", "Dán cạnh bảng mở rộng bảng"],
  ["tm-hints", "Gợi ý tên bảng"],
  ["tm-fill-dbl", "Bấm đúp tay nắm điền trong bảng"],
];

const scenario: Scenario = {
  ref: "x-parity-table-menu",
  title: "Table menu, calculated columns, paste that grows a table, table names in formula hints, fill handle stops at a table",
  async run(h: Harness) {
    const p = await projectWith(h, "Parity 11 QA", [["parity11-xlsx", FILE]]);
    CTX.projectId = p.project.id;
    CTX.abs = p.abs(FILE);

    const opened = await h.step(
      "tm-calc",
      "Cột tính toán",
      "Bảng Sales A1:C4. Chuột phải C2, Chèn > Chèn cột bảng bên phải: D1 = Column1. Gõ =B2*10 vào D2: D2:D4 = 10/20/30. ⌘Z một lần: D3:D4 trống, D2 vẫn còn.",
      async (s) => {
        await openFromTree(FILE);
        await testId("canvas-sheet-viewer", document, 20_000);
        await waitFor(() => (grid().sheet?.() === "Menu" ? version() : null), "the sheet layout", 20_000);
        await sleep(500);
        const before = await fileBytes(CTX.abs);
        await clickCell(1, 2);
        await menuWrite(1, 2, "table-cols-right");
        const r = await tableIs("Sales", rect(0, 0, 3, 3));
        s.must(!!r && sameRect(r, rect(0, 0, 3, 3)), `Sales grows to A1:D4 (${show(r)})`);
        s.check((await shows(0, 3, "Column1")) === "Column1", `D1 reads ${await text(0, 3)}`);
        await typeAndFill(1, 3, "=B2*10", "D4", "B4*10");
        const got = [await shows(1, 3, "10"), await shows(2, 3, "20"), await shows(3, 3, "30")];
        s.check(got.join("/") === "10/20/30", `D2:D4 show ${got.join("/")}`);
        await s.shot("calc");
        await wrote("⌘Z the fill", () => gridKey("z", { meta: true }));
        s.check((await formulaOf("D3")) === "" && (await formulaOf("D4")) === "", `⌘Z empties D3:D4 (${await formulaOf("D3")} / ${await formulaOf("D4")})`);
        s.check((await formulaOf("D2")) === "B2*10", `D2 keeps ${await formulaOf("D2")}`);
        await undoAll(s, 2, before);
      },
    );
    if (!opened) {
      for (const [id, short] of IDS) h.skip(id, short, "", "skipped: step tm-calc failed");
      return;
    }

    await h.step(
      "tm-calc-exc",
      "Ngoại lệ cột tính toán",
      "Chèn cột bảng bên phải C, gõ =B2*10 vào D2 (cột được điền), rồi gõ =B3*99 vào D3: D3 = 198, D4 vẫn 30. Bấm D4 rồi Tab: dòng mới 5, D5 có công thức B5*10.",
      async (s) => {
        const before = await fileBytes(CTX.abs);
        await clickCell(1, 2);
        await menuWrite(1, 2, "table-cols-right");
        await tableIs("Sales", rect(0, 0, 3, 3));
        await typeAndFill(1, 3, "=B2*10", "D4", "B4*10");
        await typeCell(2, 3, "=B3*99");
        await sleep(800);
        s.check((await shows(2, 3, "198")) === "198", `D3 shows ${await text(2, 3)}`);
        s.check((await formulaOf("D4")) === "B4*10" && (await text(3, 3)) === "30", `D4 stays ${await formulaOf("D4")} → ${await text(3, 3)}`);
        await clickCell(3, 3);
        await wrote("Tab on D4", () => gridKey("Tab"));
        const r = await tableIs("Sales", rect(0, 0, 4, 3));
        s.check(!!r && sameRect(r, rect(0, 0, 4, 3)), `Tab adds row 5 (${show(r)})`);
        s.check((await formulaOf("D5")) === "B5*10", `D5 holds ${await formulaOf("D5")}`);
        await s.shot("exception");
        await undoAll(s, 5, before);
      },
    );

    await h.step(
      "tm-rows",
      "Chèn dòng bảng",
      "Chọn B3, Chèn > Chèn dòng bảng phía trên: A3 trống, A4 = Item 2, E3 = side 2 không đổi, A8 = under, G1 = 6. ⌘Z trả lại file.",
      async (s) => {
        const before = await fileBytes(CTX.abs);
        await clickCell(2, 1);
        await menuWrite(2, 1, "table-rows-above");
        const r = await tableIs("Sales", rect(0, 0, 4, 2));
        s.check(!!r && sameRect(r, rect(0, 0, 4, 2)), `Sales is A1:C5 (${show(r)})`);
        s.check((await text(2, 0)) === "", `A3 is empty (${await text(2, 0)})`);
        s.check((await text(3, 0)) === "Item 2", `A4 reads ${await text(3, 0)}`);
        s.check((await text(2, 4)) === "side 2", `E3 stays ${await text(2, 4)}`);
        s.check((await text(7, 0)) === "under", `A8 reads ${await text(7, 0)}`);
        s.check((await shows(0, 6, "6")) === "6", `G1 shows ${await text(0, 6)}`);
        await undoAll(s, 1, before);
      },
    );

    await h.step(
      "tm-rows-del",
      "Xóa dòng bảng",
      "Chọn A2:A4, Xóa > Xóa dòng bảng: bảng còn A1:C2 với một dòng trống (C2 giữ công thức). ⌘Z trả lại file.",
      async (s) => {
        const before = await fileBytes(CTX.abs);
        await dragCells(1, 0, 3, 0);
        await menuWrite(2, 0, "table-rows-delete");
        const r = await tableIs("Sales", rect(0, 0, 1, 2));
        s.check(!!r && sameRect(r, rect(0, 0, 1, 2)), `Sales is A1:C2 (${show(r)})`);
        s.check((await text(1, 0)) === "", `A2 is empty (${await text(1, 0)})`);
        s.check((await formulaOf("C2")).includes("Qty"), `C2 keeps its formula (${await formulaOf("C2")})`);
        await undoAll(s, 1, before);
      },
    );

    await h.step(
      "tm-cols",
      "Chèn và xóa cột bảng",
      "Chọn B2, Chèn > Chèn cột bảng bên trái: B1 = Column1, cột Qty sang C, G1 sang H1 = 6. Xóa > Xóa cột bảng trên C: hỏi về #REF!; Hủy không ghi gì, Xóa thì bỏ cột Qty. ⌘Z trả lại file.",
      async (s) => {
        const before = await fileBytes(CTX.abs);
        await clickCell(1, 1);
        await menuWrite(1, 1, "table-cols-left");
        const r = await tableIs("Sales", rect(0, 0, 3, 3));
        s.check(!!r && sameRect(r, rect(0, 0, 3, 3)), `Sales is A1:D4 (${show(r)})`);
        s.check((await shows(0, 1, "Column1")) === "Column1", `B1 reads ${await text(0, 1)}`);
        s.check((await text(0, 2)) === "Qty", `C1 reads ${await text(0, 2)}`);
        s.check((await shows(0, 7, "6")) === "6", `H1 shows ${await text(0, 7)}`);
        const mid = await fileBytes(CTX.abs);
        await clickCell(1, 2);
        await cellMenu(1, 2, "table-cols-delete");
        const d = await waitDialog("the #REF! question");
        s.check(d.text.includes("#REF!"), `the dialog names #REF! (${d.text.trim().slice(0, 120)})`);
        await answerDialog("cancel");
        await sleep(400);
        s.check(sameBytes(await fileBytes(CTX.abs), mid), "Cancel writes nothing");
        await clickCell(1, 2);
        await cellMenu(1, 2, "table-cols-delete");
        await waitDialog("the #REF! question");
        await wrote("delete Qty with #REF!", () => answerDialog("confirm"));
        const r2 = await tableIs("Sales", rect(0, 0, 3, 2));
        s.check(!!r2 && sameRect(r2, rect(0, 0, 3, 2)), `Qty is gone: Sales is A1:C4 (${show(r2)})`);
        s.check((await text(0, 2)) === "Amount", `C1 reads ${await text(0, 2)}`);
        await s.shot("cols");
        await undoAll(s, 2, before);
      },
    );

    await h.step(
      "tm-paste",
      "Dán cạnh bảng mở rộng bảng",
      "Chọn A5 và dán hai dòng (Item 4 / 4, Item 5 / 5): bảng thành A1:C6 và C5:C6 có công thức tính toán. ⌘Z một lần bỏ phần mở rộng, lần hai bỏ phần dán.",
      async (s) => {
        const before = await fileBytes(CTX.abs);
        await clickCell(4, 0);
        await wrote("paste at A5", () => paste("Item 4\t4\nItem 5\t5"));
        const r = await tableIs("Sales", rect(0, 0, 5, 2));
        s.check(!!r && sameRect(r, rect(0, 0, 5, 2)), `Sales grows to A1:C6 (${show(r)})`);
        s.check((await formulaOf("C5")).includes("Qty") && (await formulaOf("C6")).includes("Qty"), `C5:C6 hold ${await formulaOf("C5")} / ${await formulaOf("C6")}`);
        await s.shot("paste");
        await wrote("⌘Z the expansion", () => gridKey("z", { meta: true }));
        const r1 = await tableIs("Sales", rect(0, 0, 3, 2));
        s.check(!!r1 && sameRect(r1, rect(0, 0, 3, 2)) && (await text(4, 0)) === "Item 4", `one ⌘Z: Sales is A1:C4 again (${show(r1)}), A5 keeps ${await text(4, 0)}`);
        await undoAll(s, 1, before);
      },
    );

    await h.step(
      "tm-hints",
      "Gợi ý tên bảng",
      "Ở ô J2 gõ =SUM(Sa: danh sách có Sales. Tab: =SUM(Sales[ và danh sách hiện Item/Qty/Amount. Gõ Q rồi Tab: =SUM(Sales[Qty].",
      async (s) => {
        const ed = await openEditor(1, 9, "=");
        await setText(ed, "=SUM(Sa");
        await waitFor(() => (listed().includes("Sales") ? true : null), "Sales in the list", 5000).catch(() => null);
        s.check(listed().includes("Sales"), `the list offers ${listed().join(", ")}`);
        const i = listed().indexOf("Sales");
        for (let k = 0; k < i; k++) press("ArrowDown", {}, ed);
        press("Tab", {}, ed);
        await sleep(250);
        s.check(ed.value === "=SUM(Sales[", `Tab gives "${ed.value}"`);
        await waitFor(() => (listed().length >= 3 ? true : null), "the columns", 5000).catch(() => null);
        s.check(["Item", "Qty", "Amount"].every((c) => listed().includes(c)), `the columns are listed (${listed().join(", ")})`);
        await setText(ed, "=SUM(Sales[Q");
        await waitFor(() => (listed()[0] === "Qty" ? true : null), "Qty first", 5000).catch(() => null);
        press("Tab", {}, ed);
        await sleep(250);
        s.check(ed.value === "=SUM(Sales[Qty]", `Tab gives "${ed.value}"`);
        await s.shot("hints");
        press("Escape", {}, ed);
        press("Escape", {}, ed);
        await waitFor(() => !byTestId("canvas-cell-editor"), "the editor to close", 5000).catch(() => {});
      },
    );

    await h.step(
      "tm-fill-dbl",
      "Bấm đúp tay nắm điền trong bảng",
      "Sheet Fill: bảng Tot A1:B5 có dòng tổng, cột A còn dữ liệu tới A9. Chọn B2 (10), bấm đúp tay nắm điền: B3:B4 = 10, dòng tổng B5 giữ công thức, B6 trống. ⌘Z trả lại file.",
      async (s) => {
        await toSheet("Fill");
        const before = await fileBytes(CTX.abs);
        await clickCell(1, 1);
        await sleep(300);
        const handle = await testId("canvas-fill-handle", root(), 3000);
        await wrote("double-click the fill handle", () => {
          handle.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true, composed: true, detail: 2 }));
        });
        const part = "xl/worksheets/sheet2.xml";
        s.check((await shows(3, 1, "10", "Fill")) === "10", `B4 shows ${await text(3, 1, "Fill")}`);
        s.check((await formulaOf("B5", part)).toUpperCase().includes("SUBTOTAL"), `B5 keeps ${await formulaOf("B5", part)}`);
        s.check((await text(5, 1, "Fill")) === "", `B6 stays empty (${await text(5, 1, "Fill")})`);
        await s.shot("fill");
        await undoAll(s, 1, before);
      },
    );
  },
};

export default scenario;
