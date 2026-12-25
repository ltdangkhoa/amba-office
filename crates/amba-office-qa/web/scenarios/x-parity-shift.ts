/**
 * Insert / Delete cells beside other things of the sheet, on the synthetic `parity4-xlsx` (sheet
 * `Dữ liệu`: the table `Table1` on A1:B3 with D1 `=SUM(Table1[Số])`; E2 bold over E3 plain; a
 * chart anchored F3:G6; H3 `Ghi chú`; I1 a list rule `x,y` with the in-cell arrow hidden, `stop`):
 *
 * - inserted cells take the format of the cell above (shift down) or to the left (shift right);
 * - a chart moves with the cells shifted under it; a shift that would cut it is refused;
 * - a table the band holds whole moves, with its filter; one it only partly holds is refused;
 * - a threaded comment follows its cell, on a cell shift and on an entire-row insert;
 * - a list rule with its arrow hidden shows no ▾ and opens no list, but still checks values.
 *
 * Every step undoes its own writes and compares the file's bytes with how the step found them.
 */
import { byTestId, click, press, sleep, testId, waitFor } from "../dom";
import { answerDialog, waitDialog } from "../dialog";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipNames, zipPart } from "../files";
import { clickCell, displayed, dragCells, engineFormat, grid, gridKey, selection, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import { texts } from "../slides";
import type { Scenario } from "../scenario";

const FILE = "desk/Parity4.xlsx";
const SHEET = "Dữ liệu";
const AUTHOR = "Kế toán";
const NOTE = "Số này lấy từ sao kê tháng 3";
const REPLY = "Đã đối chiếu";
const LIST_ERROR = "Chỉ nhập x hoặc y";

const root = () => viewerRoot() as HTMLElement;
const notice = () => byTestId("canvas-notice", root())?.textContent?.trim() ?? "";
/** Whether the notice shows one of `want` (English or Vietnamese). */
const shows = (want: string[]) => want.some((w) => notice().includes(w));
const editorEl = () => document.querySelector<HTMLTextAreaElement>('[data-testid="canvas-cell-editor"]');

/** The Insert / Delete dialog: `choice` picked and OK. */
async function answerStructure(choice: string) {
  const dlg = await testId("canvas-structure-dialog", viewerRoot(), 4000);
  const radio = byTestId(`canvas-structure-${choice}`, dlg) as HTMLInputElement | null;
  if (!radio) throw new Error(`the dialog has no option ${choice}`);
  click(radio);
  await sleep(50);
  if (!radio.checked) throw new Error(`the option ${choice} did not check`);
  click(byTestId("canvas-structure-ok", dlg)!);
  await waitFor(() => !byTestId("canvas-structure-dialog", viewerRoot()), "the dialog to close", 3000);
}

/** ⌘⇧= on the selection, then `choice` in the dialog. */
async function insertCells(choice: string) {
  await gridKey("=", { meta: true, shift: true });
  await answerStructure(choice);
}

/** The (from, to) cells (0-based row, col) of every anchor of the sheet's drawing, in file order. */
function anchors(xml: string): Array<[number, number, number, number]> {
  const out: Array<[number, number, number, number]> = [];
  const cell = (s: string) => [Number(/<xdr:col>(\d+)</.exec(s)?.[1] ?? -1), Number(/<xdr:row>(\d+)</.exec(s)?.[1] ?? -1)];
  for (const m of xml.matchAll(/<xdr:from>([\s\S]*?)<\/xdr:from>\s*<xdr:to>([\s\S]*?)<\/xdr:to>/g)) {
    const [fc, fr] = cell(m[1]);
    const [tc, tr] = cell(m[2]);
    out.push([fr, fc, tr, tc]);
  }
  return out;
}

/** Types `text` into the selected cell's editor (opened by its first key) and presses Enter there. */
async function typeEnter(text: string) {
  press(text[0], {}, grid().el);
  const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
  ed.value = text;
  ed.dispatchEvent(new Event("input", { bubbles: true }));
  await sleep(50);
  press("Enter", {}, ed);
}

const scenario: Scenario = {
  ref: "x-parity-shift",
  title: "Insert / Delete cells: the neighbour's format, charts, whole tables and threads move; a list without its arrow still checks values",
  async run(h: Harness) {
    const p = await projectWith(h, "Parity 4 QA", [["parity4-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: SHEET };
    const cells = () => displayed(f, 0, 0, 12, 12);
    const text = async (at: string) => (await cells()).get(at)?.text ?? "";
    const notes = async () => (await host().notes(f)).comments;
    const drawing = async () => {
      const name = (await zipNames(abs)).find((n) => /^xl\/drawings\/drawing\d+\.xml$/.test(n)) ?? "";
      return anchors((await zipPart(abs, name)) ?? "");
    };
    const tableXml = async () => {
      const name = (await zipNames(abs)).find((n) => /^xl\/tables\/table\d+\.xml$/.test(n)) ?? "";
      return (await zipPart(abs, name)) ?? "";
    };

    /** One write: waits until it landed. */
    async function wrote(what: string, act: () => Promise<void> | void) {
      const prev = version();
      await act();
      await settle(prev, what);
    }

    /** ⌘Z `n` times, then the file must equal `before` byte for byte. */
    async function undoTo(s: StepContext, n: number, before: Uint8Array) {
      for (let i = 0; i < n; i++) await wrote(`⌘Z ${i + 1}`, () => gridKey("z", { meta: true }));
      await sleep(300);
      s.check(sameBytes(await fileBytes(abs), before), `${n} × ⌘Z give back the file byte for byte`);
    }

    /** A refused shift: the notice reads `refusal` and the file did not change. */
    async function refused(s: StepContext, refusal: "canvas_shift_refused_object" | "canvas_shift_refused_table", before: Uint8Array) {
      const want = texts(refusal);
      await waitFor(() => (shows(want) ? true : null), `the refusal "${want[0]}"`, 8000).catch(() => null);
      s.check(shows(want), `${refusal}: the notice reads "${notice()}"`);
      await sleep(300);
      s.check(sameBytes(await fileBytes(abs), before), `${refusal}: the file did not change`);
    }

    async function verified(s: StepContext, what: string) {
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, `${what}: the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
    }

    const opened = await h.step("x-parity-shift-format", "Ô chèn mang định dạng ô bên cạnh", "E2 in đậm, E3 thường. Chọn E3, ⌘⇧=, \"Dời ô xuống dưới\": E3 trống và in đậm (như E2), E4 là E3 cũ. Hoàn tác. Chọn F2, ⌘⇧=, \"Dời ô sang phải\": F2 in đậm (như E2), hàng 3 không đổi.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => (grid().sheet?.() === SHEET ? version() : null), "the sheet layout", 20_000);
      const before = await fileBytes(abs);
      s.must((await engineFormat(f, 1, 4)).bold && !(await engineFormat(f, 2, 4)).bold, "E2 starts bold, E3 not");
      await clickCell(2, 4);
      await wrote("insert E3 shifting down", () => insertCells("shift-down"));
      s.check((await text("E3")) === "" && (await engineFormat(f, 2, 4)).bold, `the new E3 is empty ("${await text("E3")}") and bold like E2`);
      s.check((await text("E4")) === "Thường" && !(await engineFormat(f, 3, 4)).bold, `E4 holds the old E3, still plain ("${await text("E4")}")`);
      await s.shot("down");
      await undoTo(s, 1, before);
      s.must(!(await engineFormat(f, 1, 5)).bold, "F2 starts not bold");
      await clickCell(1, 5);
      await wrote("insert F2 shifting right", () => insertCells("shift-right"));
      s.check((await engineFormat(f, 1, 5)).bold, "the new F2 is bold like E2");
      s.check(!(await engineFormat(f, 2, 5)).bold && (await text("E3")) === "Thường", "row 3 is unchanged");
      await verified(s, "after the inserts");
      await undoTo(s, 1, before);
    });
    if (!opened) {
      for (const id of ["x-parity-shift-objects", "x-parity-shift-table", "x-parity-list-hidden-arrow", "x-parity-shift-thread"]) h.skip(id, id, "", "skipped: step x-parity-shift-format failed");
      return;
    }

    await h.step("x-parity-shift-objects", "Biểu đồ dời theo ô", "Biểu đồ neo F3:G6. Chọn F2:G2, ⌘⇧=, \"Dời ô xuống dưới\": biểu đồ ở F4:G7. Hoàn tác. Chọn F4 (cắt ngang biểu đồ), \"Dời ô xuống dưới\": thông báo không thể dời vì hình/biểu đồ chỉ bị dời một phần, file không đổi.", async (s) => {
      const before = await fileBytes(abs);
      const start = await drawing();
      s.must(JSON.stringify(start) === JSON.stringify([[2, 5, 5, 6]]), `the chart starts at F3:G6 (${JSON.stringify(start)})`);
      await dragCells(1, 5, 1, 6);
      await wrote("insert F2:G2 shifting down", () => insertCells("shift-down"));
      const moved = await drawing();
      s.check(JSON.stringify(moved) === JSON.stringify([[3, 5, 6, 6]]), `the chart moved to F4:G7 (${JSON.stringify(moved)})`);
      await verified(s, "after the move");
      await s.shot("chart-moved");
      await undoTo(s, 1, before);
      // F4 lies under the chart, so a click there lands on the chart: F2, then ↓ ↓ as the user does.
      await clickCell(1, 5);
      await gridKey("ArrowDown");
      await gridKey("ArrowDown");
      const a = grid().active.value;
      s.must(a.row === 3 && a.col === 5 && selection().lastCol === 5, `F4 alone is selected (row ${a.row}, col ${a.col})`);
      await insertCells("shift-down");
      await refused(s, "canvas_shift_refused_object", before);
      await s.shot("chart-refused");
    });

    await h.step("x-parity-shift-table", "Bảng dời nguyên khối", "Bảng A1:B3. Chọn A1:B1, ⌘⇧=, \"Dời ô xuống dưới\": bảng ở A2:B4 với nút lọc, D1 vẫn =SUM(Table1[Số]) = 3. Hoàn tác. Chọn A1, \"Dời ô xuống dưới\": thông báo không thể dời một phần của bảng, file không đổi.", async (s) => {
      const before = await fileBytes(abs);
      s.must(/\bref="A1:B3"/.test(await tableXml()), "the table starts on A1:B3");
      await dragCells(0, 0, 0, 1);
      await wrote("insert A1:B1 shifting down", () => insertCells("shift-down"));
      const xml = await tableXml();
      s.check(/<table [^>]*\bref="A2:B4"/.test(xml), `the table is on A2:B4 (${/<table [^>]*\bref="([^"]+)"/.exec(xml)?.[1]})`);
      s.check(/<autoFilter [^>]*ref="A2:B4"/.test(xml), `its filter moved with it (${/<autoFilter [^>]*ref="([^"]+)"/.exec(xml)?.[1]})`);
      const t = await cells();
      s.check(t.get("A2")?.text === "Tên" && t.get("B4")?.text === "2", `the header is on row 2 (A2 = ${t.get("A2")?.text}), the last row on 4 (B4 = ${t.get("B4")?.text})`);
      s.check(t.get("D1")?.formula === "SUM(Table1[Số])" && t.get("D1")?.text === "3", `D1 = ${t.get("D1")?.formula} → ${t.get("D1")?.text}`);
      await verified(s, "after the move");
      await s.shot("table-moved");
      await undoTo(s, 1, before);
      await clickCell(0, 0);
      await insertCells("shift-down");
      await refused(s, "canvas_shift_refused_table", before);
    });

    await h.step("x-parity-list-hidden-arrow", "Danh sách ẩn mũi tên vẫn kiểm tra giá trị", "I1 có quy tắc danh sách \"x,y\" ẩn mũi tên trong ô (dừng). Chọn I1: không có nút ▾; Alt+↓ không mở gì và ô hiện hành vẫn là I1. Gõ Y, Enter: được ghi. Gõ z, Enter: bị từ chối với thông báo của quy tắc; OK, Esc: I1 vẫn là Y.", async (s) => {
      const before = await fileBytes(abs);
      await clickCell(0, 8);
      await sleep(600);
      s.check(!byTestId("canvas-validation-btn", root()), "I1 shows no ▾ button");
      press("ArrowDown", { alt: true }, grid().el);
      await sleep(600);
      s.check(!byTestId("canvas-validation-list", root()), "Alt+↓ opens no list");
      // The rule takes Alt+↓, so the active cell stays on I1.
      const still = grid().active.value;
      s.check(still.row === 0 && still.col === 8, `Alt+↓ keeps I1 active (row ${still.row + 1}, col ${still.col + 1})`);
      await clickCell(0, 8);
      await wrote("type Y in I1", () => typeEnter("Y"));
      s.check((await text("I1")).toLowerCase() === "y", `I1 reads "${await text("I1")}" in the file`);
      const written = await fileBytes(abs);
      await clickCell(0, 8);
      await typeEnter("z");
      const alert = await waitDialog("the stop alert", 5000);
      s.check(alert.kind === "alert" && alert.text.includes(LIST_ERROR), `the rule's alert: "${alert.text.trim()}"`);
      await s.shot("refused");
      await answerDialog("confirm");
      if (editorEl()) press("Escape", {}, editorEl()!);
      await waitFor(() => !editorEl(), "the editor to close on Esc", 4000).catch(() => null);
      s.check(sameBytes(await fileBytes(abs), written), "z was not written");
      s.check((await text("I1")).toLowerCase() === "y", `I1 still reads "${await text("I1")}"`);
      await undoTo(s, 1, before);
    });

    await h.step("x-parity-shift-thread", "Chuỗi ghi chú đi theo ô", `Người khác ghi chú "${NOTE}" vào H3 và trả lời "${REPLY}". Chọn H2, ⌘⇧=, "Dời ô xuống dưới": chuỗi (2 mục) ở H4. Hoàn tác: về H3. Chọn H2, ⌘⇧=, "Cả hàng": chuỗi ở H4.`, async (s) => {
      const prev = version();
      await host().writeThread(f, { row: 2, col: 7 }, AUTHOR, [NOTE, REPLY]);
      await settle(prev, "the thread").catch(() => {});
      const where = async () => (await notes()).map((n) => `${n.row},${n.col}:${1 + n.replies.length}`).join(" ");
      s.must((await where()) === "2,7:2", `the thread (note + reply) is on H3 (${await where()})`);
      const before = await fileBytes(abs);
      await clickCell(1, 7);
      await wrote("insert H2 shifting down", () => insertCells("shift-down"));
      s.check((await where()) === "3,7:2", `after the shift the thread is on H4 (${await where()})`);
      s.check((await text("H4")) === "Ghi chú", `H4 holds the old H3 ("${await text("H4")}")`);
      await verified(s, "after the shift");
      await undoTo(s, 1, before);
      s.check((await where()) === "2,7:2", `⌘Z puts it back on H3 (${await where()})`);
      await clickCell(1, 7);
      await wrote("insert entire row 2", () => insertCells("rows"));
      s.check((await where()) === "3,7:2", `after the row insert the thread is on H4 (${await where()})`);
      await verified(s, "after the row insert");
      await s.shot("thread");
      await undoTo(s, 1, before);
    });
  },
};

export default scenario;
