/**
 * Typing faster than a large file can be saved. The input method here is an imitation: the page
 * gets the events one sends, in the order WebKit sends them. The real one of macOS takes no part.
 */
import { invoke } from "@tauri-apps/api/core";
import { frames, press, testId, waitFor } from "amba-office-qa/dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "amba-office-qa/files";
import { a1, clickCell, grid, typeAtFocus } from "amba-office-qa/grid";
import { allowRelaunch, type Harness, type StepContext } from "amba-office-qa/harness";
import type { QaPlace } from "amba-office-qa/host";
import type { Scenario } from "amba-office-qa/scenario";
import { edits, enter, input, note, readDisk, shown, theEnd, written } from "../steps";

const FILE = "big/Head-200k.xlsx";
const SHEET = "Số liệu";
const COL = 2;
/** The first typed row, 150,003, from 0. */
const FIRST = 150_002;
/** Everything that is typed, and its surroundings. */
const AREA = { row: FIRST - 10, col: 0, rows: 80, cols: 8 };
const SAVES = 180_000;

/** What is typed, and what the cell then shows when that is something else. Column C has the format #,##0.00. */
const TYPED: [text: string, shows?: string][] = [
  ["Nguyễn Thị Hường"],
  ["đặt cọc 50%"],
  ["1234567", "1,234,567.00"],
  ["Trần Đức Thắng"],
  ["phường Bến Nghé"],
  ["-2500", "-2,500.00"],
  ["=SUM(D150003:D150007)"],
  ["Điện Biên Phủ"],
  ["thuế GTGT 8%"],
  ["0.5", "0.50"],
  ["Lê Thị Quỳnh Như"],
  ["chuyển khoản trước"],
  ["Đỗ Hữu Phước"],
  ["42", "42.00"],
  ["đã thanh toán đủ"],
  ["Nguyễn Thị Hường".normalize("NFD")],
  ["quận Gò Vấp"],
  ['=B150003&" ơi"'],
  ["Huỳnh Mỹ Duyên"],
  ["giảm giá đợt 2"],
  ["1000000", "1,000,000.00"],
  ["Vũ Ngọc Ánh"],
  ["xuất hoá đơn đỏ"],
  ["Bùi Tiến Dũng"],
  ["trả góp 12 tháng"],
  ["7.25", "7.25"],
  ["Phạm Khánh Uyên"],
  ["thẻ nghỉ mát Đà Lạt"],
  ["Ưu đãi khách quý"],
  ["ký gửi ở kho Thủ Đức"],
];

/** The cells of the input method, below the others. */
const IME_FIRST = FIRST + 35;
/** Each composition as it grows, first letter included. `opened`: the cell is opened first, else it is only selected. */
const COMPOSED: { opened: boolean; steps: string[]; text: string }[] = [
  { opened: false, steps: ["N", "Ng", "Ngu", "Nguy", "Nguye", "Nguyê", "Nguyên", "Nguyễn"], text: "Nguyễn" },
  { opened: true, steps: ["d", "đ", "đa", "đă", "đăt", "đặt"], text: "đặt" },
  { opened: false, steps: ["d", "đ", "đa", "đă", "đăt", "đặt"], text: "đặt" },
  { opened: false, steps: ["a", "ă", "ăn"], text: "ăn" },
  { opened: true, steps: ["T", "Th", "Thu", "Thuy", "Thuỳ"], text: "Thuỳ" },
  { opened: false, steps: ["U", "Ư"], text: "Ư" },
];
const LAST_ROW = FIRST + 60;

type Cells = Awaited<ReturnType<typeof readDisk>>;
const disk = (p: QaPlace) => readDisk(p, FILE, SHEET, AREA);
const text = (cells: Cells, row: number, col = COL) => cells.get(a1(row, col))?.text ?? "";
const number = (shownAs: string) => Number(shownAs.replace(/,/g, ""));
/** Every cell with its formula, to compare. */
const contents = (cells: Cells) => new Map([...cells].map(([at, c]) => [at, `${c.formula ?? ""}|${c.text}`]));
function differences(a: Cells, b: Cells): string[] {
  const [x, y] = [contents(a), contents(b)];
  return [...new Set([...x.keys(), ...y.keys()])].filter((at) => x.get(at) !== y.get(at)).map((at) => `${at}: ${x.get(at)} → ${y.get(at)}`);
}

async function show(row: number) {
  const g = grid();
  g.scrollTo?.(0, g.geometry.value!.rows.offset(row));
  await waitFor(() => shown(row + 1, 0) !== "", `row ${row + 2} to be shown`, 30_000);
}

/** A key as an input method marks it: the page must leave it alone. */
function methodKey(target: Element, key: string, isComposing: boolean): KeyboardEvent {
  const e = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, composed: true, isComposing });
  Object.defineProperty(e, "keyCode", { value: 229 });
  target.dispatchEvent(e);
  return e;
}

/** Types one text through composition events and presses Enter as a person does: once for the method, once for the cell. */
async function compose(s: StepContext, c: (typeof COMPOSED)[number]) {
  const cell = document.activeElement as HTMLTextAreaElement;
  s.must(cell instanceof HTMLTextAreaElement && grid().el.contains(cell), `${c.text}: a text field in the grid has the focus, so an input method can work`);
  s.check(!input() && cell.value === "", `${c.text}: no cell is open, and the field is empty`);
  const before = [grid().el.scrollLeft, grid().el.scrollTop].join();
  if (c.opened) {
    press("Backspace", {}, cell);
    await testId("canvas-cell-editor", document, 5000);
    await frames(1);
  } else {
    const e = methodKey(cell, c.steps[0]!, false);
    s.check(!e.defaultPrevented, `${c.text}: the page leaves the first letter to the input method`);
  }
  cell.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true, data: "" }));
  let last = "";
  const wrong: string[] = [];
  for (const data of c.steps) {
    if (last || c.opened) methodKey(cell, data.at(-1)!, true);
    cell.dispatchEvent(new CompositionEvent("compositionupdate", { bubbles: true, data }));
    cell.setRangeText(data, 0, last.length, "end");
    cell.dispatchEvent(new InputEvent("input", { bubbles: true, data, inputType: "insertCompositionText", isComposing: true }));
    last = data;
    await frames(1);
    if (input() !== cell || document.activeElement !== cell || cell.value !== data) wrong.push(data);
  }
  s.check(wrong.length === 0, `${c.text}: the same field is the open cell from the first letter on${wrong.length ? `, not at ${wrong.join(", ")}` : ""}`);
  s.check([grid().el.scrollLeft, grid().el.scrollTop].join() === before, `${c.text}: the sheet has not moved`);
  cell.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true, data: last }));
  // WebKit sends the Enter that ends a composition after compositionend, still marked 229.
  methodKey(cell, "Enter", false);
  await frames(1);
  s.check(input() === cell && cell.value === c.text, `${c.text}: the Enter of the input method leaves the cell open with "${cell.value}"`);
  if (input()) enter();
  await frames(1);
}

/** Checks every typed cell in the file. */
function allThere(s: StepContext, cells: Cells, before: Cells) {
  const wrong: string[] = [];
  const expect = (row: number, want: string) => {
    const got = text(cells, row);
    if (got !== want) wrong.push(`${a1(row, COL)} holds "${got}", not "${want}"`);
  };
  TYPED.forEach(([typed, shows], i) => {
    const row = FIRST + i;
    if (!typed.startsWith("=")) return expect(row, shows ?? typed);
    const formula = cells.get(a1(row, COL))?.formula ?? "";
    if (formula !== typed.slice(1)) wrong.push(`${a1(row, COL)} holds the formula "${formula}"`);
    if (typed.startsWith("=B")) return expect(row, `${text(before, FIRST, 1)} ơi`);
    const sum = [0, 1, 2, 3, 4].reduce((n, k) => n + number(text(before, FIRST + k, 3)), 0);
    if (Math.abs(number(text(cells, row)) - sum) > 0.001) wrong.push(`${a1(row, COL)} shows ${text(cells, row)}, not ${sum}`);
  });
  s.check(wrong.length === 0, `all ${TYPED.length} typed cells are in the file${wrong.length ? `: ${wrong.join("; ")}` : ""}`);
  // Only what was typed, and the sums of those rows in column H, may differ.
  const typedRows = new Set(TYPED.map((_, i) => FIRST + i));
  const others = differences(before, cells).filter((d) => {
    const [, col, row] = /^([A-Z]+)(\d+):/.exec(d)!;
    return !((col === "C" || col === "H") && typedRows.has(Number(row) - 1)) && Number(row) - 1 < IME_FIRST;
  });
  s.check(others.length === 0, `no other cell has changed${others.length ? `: ${others.join("; ")}` : ""}`);
}

async function first(h: Harness): Promise<void> {
  const p = await projectWith(h, "stress", [
    ["perf-bctc-xlsx", "desk/BCTC.xlsx"],
    ["big-xlsx-10", FILE],
  ]);

  await h.step("stress-0", "A formatted workbook", "Open a financial report with formats and merged cells: a picture to look at.", async () => {
    await openFromTree("desk/BCTC.xlsx");
    await waitFor(() => grid().layoutComplete?.() && [0, 1, 2, 3, 4, 5].some((r) => shown(r, 0) || shown(r, 1)), "the report", 30_000);
    await frames(10);
  });

  await openFromTree(FILE);
  await waitFor(() => grid().geometry.value?.lastRow === 200_000 && grid().layoutComplete?.(), "the whole sheet", 120_000);
  const original = await fileBytes(p.abs(FILE));
  const before = await disk(p);
  let typed: Cells | null = null;

  const fast = await h.step("stress-1", "30 cells without waiting", "Type 30 cells down column C, Enter between them, never waiting for a save: names with several marks, numbers and two formulas. Every value is in the file, in its cell.", async (s) => {
    await show(FIRST - 2);
    await clickCell(FIRST, COL);
    const t0 = performance.now();
    let during = 0;
    for (const [value] of TYPED) {
      if (edits().saving) during++;
      press("Enter", {}, await typeAtFocus(value));
      await frames(1);
    }
    const typing = Math.round(performance.now() - t0);
    s.check(during > 0, `${during} of ${TYPED.length} cells were opened during a save`);
    await written(SAVES);
    s.note(`typed in ${typing} ms, ${during} cells opened during a save, all saved after ${Math.round(performance.now() - t0)} ms, ${edits().undo} steps to undo`);
    const cells = await disk(p);
    allThere(s, cells, before);
    await show(FIRST - 2);
    const wrong = TYPED.map((_, i) => FIRST + i).filter((row) => shown(row, COL) !== "" && shown(row, COL) !== text(cells, row));
    s.check(wrong.length === 0, `the grid shows what the file holds${wrong.length ? `, not in rows ${wrong.join(", ")}` : ""}`);
  });

  await h.step("stress-2", "An input method, imitated", "Type six words through composition events, as Telex sends them: letter by letter, four of them on a cell that is only selected (\"đ\", \"ă\" and \"Ư\" among their first letters), some begun during a save. No first letter is lost or doubled, and the Enter that ends a word does not save the cell.", async (s) => {
    await show(IME_FIRST - 5);
    await clickCell(IME_FIRST, COL);
    let during = 0;
    for (const c of COMPOSED) {
      if (edits().saving) during++;
      await compose(s, c);
    }
    s.check(during > 0, `${during} of ${COMPOSED.length} words were begun during a save`);
    await written(SAVES);
    const cells = await disk(p);
    COMPOSED.forEach((c, i) => s.check(text(cells, IME_FIRST + i) === c.text, `${a1(IME_FIRST + i, COL)} in the file: "${text(cells, IME_FIRST + i)}"`));
    typed = cells;
  });

  await h.step("stress-3", "Undo everything, then redo everything", "Press ⌘Z fast until every step is undone: the file has the contents from before the typing. Then ⌘⇧Z the same way: everything is back.", async (s) => {
    s.must(!!typed, "the typing went through");
    const steps = TYPED.length + COMPOSED.length;
    s.check(edits().undo === steps, `${edits().undo} steps to undo after ${steps} cells`);
    const run = async (key: "undo" | "redo") => {
      const t0 = performance.now();
      for (let i = 0; i < steps; i++) {
        press("z", { meta: true, shift: key === "redo" }, grid().el);
        await frames(1);
      }
      const pressed = Math.round(performance.now() - t0);
      // Between two queued steps nothing is saved for a moment: only the count says that all have run.
      await waitFor(() => edits()[key] === 0, `every ${key}`, SAVES).catch(() => {});
      await written(SAVES);
      s.note(`${key}: ${steps} presses in ${pressed} ms, done after ${Math.round(performance.now() - t0)} ms; then ${edits().undo} to undo, ${edits().redo} to redo`);
      return edits();
    };
    const undone = await run("undo");
    s.check(undone.undo === 0 && undone.redo === steps, `after ⌘Z: ${undone.undo} steps to undo, ${undone.redo} to redo; the notice says: ${note()}`);
    const back = differences(before, await disk(p));
    s.check(back.length === 0, `the cells are as before the typing${back.length ? `, but ${back.slice(0, 5).join("; ")}` : ""}`);
    s.note(`the file is ${sameBytes(await fileBytes(p.abs(FILE)), original) ? "byte-identical to" : "not byte-identical to"} the one before the typing`);
    await show(FIRST - 2);
    await s.shot("undone");
    const redone = await run("redo");
    s.check(redone.redo === 0 && redone.undo === steps, `after ⌘⇧Z: ${redone.undo} steps to undo, ${redone.redo} to redo`);
    const again = differences(typed!, await disk(p));
    s.check(again.length === 0, `everything typed is back${again.length ? `, but ${again.slice(0, 5).join("; ")}` : ""}`);
    const { problems } = await officeVerify(p.abs(FILE));
    s.check(problems.length === 0, `the file is sound${problems.join("; ")}`);
    await show(FIRST - 2);
    await s.shot("redone");
  });
  if (!fast) return;

  // The close, at the speed of a person who does not wait. The checks are in the second start.
  await show(LAST_ROW - 5);
  await allowRelaunch(h);
  await clickCell(LAST_ROW, COL);
  for (const value of ["đang lưu", "chưa Enter"]) {
    const cell = await typeAtFocus(value);
    if (value === "đang lưu") press("Enter", {}, cell);
    await frames(1);
  }
  if (!edits().saving || !input()) throw new Error("no save was running when the window was closed");
  await invoke("qa_close_window", { relaunch: true });
  await theEnd();
}

const scenario: Scenario = {
  ref: "typing-stress",
  title: "Typing faster than a large file is saved",
  async run(h) {
    if (h.config.phase !== 2) return first(h);
    const p = await projectWith(h, "stress", []);
    await h.step("stress-4", "Close during a save", "Type a cell, then another one without Enter while the first is saved, and close the window. After a new start both texts are in the file.", async (s) => {
      const cells = await disk(p);
      s.check(text(cells, LAST_ROW) === "đang lưu", `${a1(LAST_ROW, COL)} in the file: "${text(cells, LAST_ROW)}"`);
      s.check(text(cells, LAST_ROW + 1) === "chưa Enter", `${a1(LAST_ROW + 1, COL)} in the file: "${text(cells, LAST_ROW + 1)}"`);
      const { problems } = await officeVerify(p.abs(FILE));
      s.check(problems.length === 0, `the file is sound${problems.join("; ")}`);
      await openFromTree(FILE);
      await waitFor(() => grid().geometry.value?.lastRow === 200_000 && grid().layoutComplete?.(), "the whole sheet", 120_000);
      await show(LAST_ROW - 5);
      await waitFor(() => shown(LAST_ROW + 1, COL) === "chưa Enter", "the last text to be shown", 10_000);
    });
  },
};
export default scenario;
