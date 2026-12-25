/**
 * The Excel editing basics that had only component tests, against the real app on the
 * synthetic BCTC workbook (`bctc-xlsx`, sheet `CĐKT`: header row 1, items 2-7, amounts in C and
 * D, total row 8) and the legacy `xls-structure` book:
 *
 * - the Number menu of the format bar: the Vietnamese presets and "Định dạng khác…" with its
 *   live preview, on an .xlsx and on an .xls (saved as .xls);
 * - point mode: a click or a drag while typing a formula inserts the reference, each range in
 *   its own colour;
 * - pasting Excel's HTML (a recorded clipboard fixture) keeps the styles, merges and number
 *   formats; paste values only keeps the values;
 * - autofit by double-clicking the column border;
 * - a long `General` number in a default column is shortened like Excel and shows more digits
 *   once the column is wider;
 * - a Vietnamese word typed through a marked-text IME (Telex, composition events) into the cell
 *   editor: the editor follows the marked text, keeps the focus, and Enter writes the word once.
 *
 * - Delete with several ranges selected (⌘-click), the last one a single cell.
 *
 * Every write is undone with one ⌘Z and the file must equal the bytes before it.
 */
import EXCEL_HTML from "../fixtures/excel-clipboard.html?raw";
import { byTestId, click, clickAt, drag, frames, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { bar, cellPoint, clickCell, colEdgeX, control, displayed, dragCells, engineFormat, grid, gridKey, headerY, settle, version, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { isCompoundFile, openXls } from "../xls";
import type { Scenario } from "../scenario";

const FILE = "desk/BCTC.xlsx";
const XLS = "desk/Structure.xls";
const SHEET = "CĐKT";
const VND = '#,##0 "₫"';

/** Opens the Number menu and picks the entry `value` (`fb-number-<value>`; a code has quotes in its id). */
async function pickNumber(value: string) {
  click(await control("number"));
  const item = await waitFor(() => Array.from(bar().querySelectorAll<HTMLElement>('[data-testid^="fb-number-"]')).find((e) => e.dataset.testid === `fb-number-${value}`) ?? null, `the Number menu entry ${value}`, 3000);
  click(item);
  await frames(2);
}

/** The ids of the Number menu's entries, in order (the menu opened and closed again). */
async function numberMenu(): Promise<string[]> {
  click(await control("number"));
  const items = await waitFor(() => {
    const all = Array.from(bar().querySelectorAll<HTMLElement>('[data-testid^="fb-number-"]'));
    return all.length ? all : null;
  }, "the Number menu", 3000);
  const ids = items.map((e) => e.dataset.testid!.replace(/^fb-number-/, ""));
  click(await control("number"));
  await frames(2);
  return ids;
}

/** One write by `act`: waits for the new version. */
async function wrote(what: string, act: () => Promise<void>) {
  const prev = version();
  await act();
  await settle(prev, what);
}

/** ⌘Z once: the file goes back to the state before the last write. */
async function undo(what: string) {
  await wrote(what, () => gridKey("z", { meta: true }));
}

/** Types `text` into a cell as the user does (a key opens the editor, Enter commits). */
async function typeIn(row: number, col: number, text: string) {
  await clickCell(row, col);
  const prev = version();
  press("x", {}, grid().el);
  const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
  ed.value = text;
  ed.dispatchEvent(new Event("input", { bubbles: true }));
  await sleep(100);
  press("Enter", {}, ed);
  await settle(prev, `typing ${text}`);
}

/**
 * A word typed through a marked-text IME into the open cell editor (macOS Telex, WebKit order, as
 * `imeCompose` in `wordHunt.ts`): compositionstart, then per keystroke keydown 229, beforeinput
 * `insertCompositionText`, compositionupdate and input with the marked text so far, then
 * compositionend with the committed word and the keyup. `each` runs after every update.
 */
async function imeIntoEditor(ed: HTMLTextAreaElement, updates: string[], each: (marked: string) => void) {
  ed.dispatchEvent(new CompositionEvent("compositionstart", { data: "", bubbles: true }));
  for (const u of updates) {
    ed.dispatchEvent(new KeyboardEvent("keydown", { key: "Process", keyCode: 229, isComposing: true, bubbles: true, cancelable: true } as KeyboardEventInit));
    ed.dispatchEvent(new InputEvent("beforeinput", { inputType: "insertCompositionText", data: u, isComposing: true, bubbles: true, cancelable: true }));
    ed.value = u;
    ed.setSelectionRange(u.length, u.length);
    ed.dispatchEvent(new CompositionEvent("compositionupdate", { data: u, bubbles: true }));
    ed.dispatchEvent(new InputEvent("input", { inputType: "insertCompositionText", data: u, isComposing: true, bubbles: true }));
    await frames(2);
    each(u);
  }
  const word = updates[updates.length - 1];
  ed.dispatchEvent(new CompositionEvent("compositionend", { data: word, bubbles: true }));
  ed.dispatchEvent(new KeyboardEvent("keyup", { key: "Process", keyCode: 229, bubbles: true } as KeyboardEventInit));
  await frames(2);
}

/** ⌘V (or ⌘⇧V) on the grid with Excel's HTML and its text on the clipboard. */
async function pasteExcel(valuesOnly: boolean) {
  // The key and the `paste` event follow each other at once, as in the app (the grid reads the
  // Clipboard API itself when no event comes within 150 ms).
  const g = grid();
  g.el.focus({ preventScroll: true });
  if (valuesOnly) press("v", { meta: true, shift: true }, g.el);
  const data = new DataTransfer();
  data.setData("text/html", EXCEL_HTML);
  data.setData("text/plain", "Báo cáo\t\tGhi chú\ndòng 2\nDoanh thu\t1,200.50\t09/12/2025\n=SUM(A1)\t3,000\t'0123");
  g.el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
}

/** The stored width of column `idx1` (1-based) in a worksheet part, or null when the part sets none. */
function colWidth(xml: string, idx1: number): number | null {
  for (const m of xml.matchAll(/<col\b[^>]*>/g)) {
    const min = Number(/min="(\d+)"/.exec(m[0])?.[1]);
    const max = Number(/max="(\d+)"/.exec(m[0])?.[1]);
    const w = /width="([\d.]+)"/.exec(m[0])?.[1];
    if (min <= idx1 && idx1 <= max && w) return Number(w);
  }
  return null;
}

/** The dialog's preview text without separators and spaces: the digits and the unit. */
const bare = (t: string) => t.replace(/[\s., ]/g, "");

async function verified(s: StepContext, abs: string, what: string) {
  const v = await officeVerify(abs);
  s.check(v.problems.length === 0, `${what}: the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
}

const scenario: Scenario = {
  ref: "x-edit-core",
  title: "Excel basics: Number menu with VN presets and a typed code (.xlsx and .xls), point mode, paste Excel HTML and values only, autofit, Telex IME in the cell editor",
  async run(h: Harness) {
    const p = await projectWith(h, "Edit core QA", [
      ["bctc-xlsx", FILE],
      ["xls-structure", XLS],
    ]);
    const abs = p.abs(FILE);
    const on = (path: string, sheet: string): SheetFile => ({ projectId: p.project.id, path, sheet });
    const cell = (row: number, col: number) => engineFormat(on(FILE, SHEET), row, col);
    const texts = (r0: number, c0: number, rows: number, cols: number) => displayed(on(FILE, SHEET), r0, c0, rows, cols);

    await h.step("x-edit-core-1", "Mở BCTC.xlsx: menu Số có các mẫu VN", "Mở BCTC.xlsx, bấm menu Định dạng số trên thanh định dạng: có Chung, Số nguyên, Số, Tiền đồng, Kế toán (2 kiểu), Phần trăm, Ngày, Văn bản và Định dạng khác….", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 20_000);
      await sleep(300);
      await clickCell(1, 1);
      const ids = await numberMenu();
      s.check(JSON.stringify(ids) === JSON.stringify(["general", "code:#,##0", "number", `code:${VND}`, "accounting", "accounting2", "percent", "date", "text", "custom"]), `menu entries ${ids.join(" | ")}`);
    });

    await h.step("x-edit-core-2", "Mẫu #,##0 ₫, ngày, %, kế toán trên B2:B3", "Chọn B2:B3 (110, 120): Tiền đồng cho \"110 ₫\", Số nguyên cho \"110\", Ngày dd/mm/yyyy, Phần trăm, Kế toán; menu hiện đúng mẫu đang dùng; mỗi lần ⌘Z trả file về từng byte.", async (s) => {
      await dragCells(1, 1, 2, 1);
      const before = await fileBytes(abs);
      const cases: Array<[string, (text: string, code: string) => boolean, string]> = [
        [`code:${VND}`, (t, c) => bare(t) === "110₫" && c.includes("₫"), "110 ₫"],
        ["code:#,##0", (t, c) => t === "110" && c === "#,##0", "110"],
        ["date", (_t, c) => c === "dd/mm/yyyy", "dd/mm/yyyy"],
        ["percent", (t, c) => c === "0%" && t === "11000%", "11000%"],
        ["accounting", (t, c) => c.includes('"-"') && !/\.0/.test(c) && t === "110", "accounting"],
      ];
      for (const [value, ok, what] of cases) {
        await wrote(what, () => pickNumber(value));
        const f = await cell(1, 1);
        const t = (await texts(1, 1, 1, 1)).get("B2")?.text ?? "";
        s.check(ok(t, f.numFormat), `${value}: B2 shows "${t}" with code ${f.numFormat}`);
        const shown = (bar().querySelector<HTMLElement>('[data-testid="fb-number"]')?.textContent ?? "").trim();
        s.check(shown.length > 0 && !/\*|undefined/.test(shown), `${value}: the menu names the format ("${shown}")`);
      }
      const b3 = await cell(2, 1);
      s.check(b3.numFormat.includes('"-"'), "B3 (the second selected cell) took the format too");
      for (let i = 0; i < cases.length; i++) await undo(`undo ${i + 1}`);
      s.check(sameBytes(before, await fileBytes(abs)), "five ⌘Z give back the file byte for byte");
    });

    await h.step("x-edit-core-3", "Định dạng khác…: gõ mã, xem trước, áp dụng", "Chọn B2, Định dạng số, Định dạng khác…: hộp hiện mã hiện tại; gõ #,##0.000 \"đ\" thì dòng xem trước hiện số của B2 theo mã đó; Enter áp dụng; mã thiếu ngoặc kép bị chặn kèm lý do.", async (s) => {
      await clickCell(1, 1);
      const before = await fileBytes(abs);
      await pickNumber("custom");
      const dlg = await testId("canvas-numfmt-dialog", document, 4000);
      const input = byTestId("canvas-numfmt-input", dlg) as HTMLInputElement;
      s.check(input.value.length > 0, `the box starts on the cell's code (${input.value})`);
      const type = async (v: string) => {
        input.value = v;
        input.dispatchEvent(new Event("input", { bubbles: true }));
        await sleep(300);
      };
      await type('#,##0 "đ');
      s.check(!!byTestId("canvas-numfmt-preview", dlg)?.textContent?.trim() && (byTestId("canvas-numfmt-ok", dlg) as HTMLButtonElement).disabled, "an unclosed quote shows its reason and OK is off");
      await type('#,##0.000 "đ"');
      const preview = await waitFor(() => byTestId("canvas-numfmt-text", dlg)?.textContent ?? null, "the live preview", 4000);
      s.check(bare(preview) === "110000đ", `the preview shows B2 under the code: "${preview}"`);
      await wrote("apply", async () => press("Enter", {}, input));
      const f = await cell(1, 1);
      s.check(f.numFormat === '#,##0.000 "đ"', `B2's code is now ${f.numFormat}`);
      s.check(!byTestId("canvas-numfmt-dialog", document), "the box closed");
      const shown = (bar().querySelector<HTMLElement>('[data-testid="fb-number"]')?.textContent ?? "").trim();
      s.check(shown.length > 0, `the menu shows the custom format ("${shown}")`);
      await undo("undo");
      s.check(sameBytes(before, await fileBytes(abs)), "⌘Z gives back the file byte for byte");
      await verified(s, abs, "after the undo");
    });

    await h.step("x-edit-core-4", "Điểm ô khi gõ công thức: bấm và kéo, mỗi vùng một màu", "Chọn F2, gõ =SUM( rồi kéo C2:C4: công thức có C2:C4 và khung màu trên lưới; gõ )+ rồi bấm D2: thêm D2 với màu khác; Enter ghi công thức.", async (s) => {
      await openFromTree(FILE);
      await waitFor(() => grid().sheet?.() === SHEET || null, "BCTC.xlsx on screen", 15_000);
      await clickCell(1, 5);
      const before = await fileBytes(abs);
      const prev = version();
      press("=", {}, grid().el);
      const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
      const set = (text: string) => {
        ed.focus();
        ed.value = text;
        ed.setSelectionRange(text.length, text.length);
        ed.dispatchEvent(new Event("input", { bubbles: true }));
      };
      set("=SUM(");
      await sleep(100);
      await dragCells(1, 2, 3, 2);
      await waitFor(() => (ed.value === "=SUM(C2:C4" ? true : null), `the dragged range in the formula (${ed.value})`, 4000);
      s.check(true, "dragging C2:C4 inserted C2:C4");
      set("=SUM(C2:C4)+");
      await sleep(100);
      await clickCell(1, 3);
      await waitFor(() => (ed.value === "=SUM(C2:C4)+D2" ? true : null), `the clicked cell in the formula (${ed.value})`, 4000);
      s.check(true, "clicking D2 inserted D2");
      const boxes = Array.from(document.querySelectorAll<HTMLElement>('[data-testid="canvas-formula-ref"]')).filter((b) => b.getBoundingClientRect().width > 0);
      const colours = new Set(boxes.map((b) => b.dataset.color));
      s.check(boxes.length === 2 && colours.size === 2, `two references, two colours (${boxes.length} boxes, ${[...colours].join(", ")})`);
      press("Enter", {}, ed);
      await settle(prev, "the formula");
      const f = (await texts(1, 5, 1, 1)).get("F2");
      s.check(f?.formula === "SUM(C2:C4)+D2", `F2 = ${f?.formula}`);
      s.check(!!f?.text && f.text !== "0", `F2 shows ${f?.text}`);
      await undo("undo");
      s.check(sameBytes(before, await fileBytes(abs)), "⌘Z gives back the file byte for byte");
    });

    await h.step("x-edit-core-5", "Dán HTML từ Excel giữ kiểu, ⌘⇧V chỉ giữ giá trị", "Dán HTML copy từ Excel vào F2: ô gộp, đậm, nền vàng, số 1.200,50 giữ định dạng; dán lại vào F8 bằng ⌘⇧V: chỉ còn chữ và số, không kiểu. Mỗi lần ⌘Z trả file về từng byte.", async (s) => {
      const before = await fileBytes(abs);
      await clickCell(1, 5);
      await wrote("paste with styles", () => pasteExcel(false));
      const head = await cell(1, 5);
      s.check(head.bold && head.fill === "FFFF00", `F2 is bold on yellow (bold ${head.bold}, fill ${head.fill})`);
      s.check(!!head.merged && head.merged.lastCol === 6, "F2:G2 is merged as Excel had it");
      const amount = await cell(2, 6);
      s.check(amount.numFormat.includes("#,##0.00"), `G3 keeps its number format (${amount.numFormat})`);
      const t = await texts(1, 5, 3, 3);
      s.check(t.get("G3")?.text === "1,200.50", `G3 shows ${t.get("G3")?.text}`);
      s.check(t.get("F2")?.text === "Báo cáo" && t.get("H2")?.text?.includes("dòng 2") === true, "the text came with the styles");
      s.check(t.get("F4")?.formula == null && t.get("F4")?.text === "=SUM(A1)", `text that looks like a formula stays text (${t.get("F4")?.text})`);
      await undo("undo paste");
      s.check(sameBytes(before, await fileBytes(abs)), "⌘Z gives back the file byte for byte");

      await clickCell(7, 5);
      await wrote("paste values", () => pasteExcel(true));
      const plain = await cell(7, 5);
      s.check(!plain.bold && plain.fill === null && plain.merged === null, `F8 has no style (bold ${plain.bold}, fill ${plain.fill}, merged ${JSON.stringify(plain.merged)})`);
      const v = await texts(7, 5, 3, 3);
      s.check(v.get("F8")?.text === "Báo cáo" && v.get("G9")?.text === "1200.5", `the values came: F8 "${v.get("F8")?.text}", G9 "${v.get("G9")?.text}"`);
      s.check((await cell(8, 6)).numFormat === "General", "G9 stays General");
      await undo("undo paste values");
      s.check(sameBytes(before, await fileBytes(abs)), "⌘Z gives back the file byte for byte");
      await verified(s, abs, "after the undos");
    });

    await h.step("x-edit-core-6", "Tự giãn cột: bấm đúp biên cột B", "Gõ một câu dài vào B10, bấm đúp biên phải cột B: cột B rộng ra vừa câu đó; ⌘Z trả bề rộng cũ.", async (s) => {
      await typeIn(9, 1, "Ghi chú dài để kiểm tra tự giãn cột");
      const part = "xl/worksheets/sheet1.xml";
      const before = await fileBytes(abs);
      const w0 = colWidth((await zipPart(abs, part)) ?? "", 2);
      const g = grid();
      const x = colEdgeX(1);
      const y = headerY();
      await wrote("autofit", async () => {
        g.el.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, detail: 2 }));
      });
      const w1 = colWidth((await zipPart(abs, part)) ?? "", 2);
      s.check(w0 !== null && w1 !== null && w1 > w0 + 5, `column B grew from ${w0} to ${w1}`);
      await undo("undo");
      const w2 = colWidth((await zipPart(abs, part)) ?? "", 2);
      s.check(w2 === w0, `⌘Z gives back the width (${w2})`);
      await undo("undo typing");
      s.check(sameBytes(before, await fileBytes(abs)) === false, "the typed text is gone after the second ⌘Z");
      await verified(s, abs, "after the undos");
    });

    await h.step("x-edit-core-7", "Định dạng số trên .xls, lưu lại .xls", "Mở Structure.xls, chọn A1:A2, Tiền đồng, rồi chọn A1 và Định dạng khác… gõ 0.00 \"x\": file vẫn là .xls, A1 hiện 1 ₫ rồi 1.00 x; mỗi lần ⌘Z trả file về từng byte.", async (s) => {
      await openXls(XLS, "Tổng");
      const xabs = p.abs(XLS);
      const before = await fileBytes(xabs);
      const a1 = () => engineFormat(on(XLS, "Tổng"), 0, 0);
      const text = async () => (await displayed(on(XLS, "Tổng"), 0, 0, 1, 1)).get("A1")?.text ?? "";
      await dragCells(0, 0, 1, 0);
      await wrote("dong", () => pickNumber(`code:${VND}`));
      await clickCell(0, 0);
      s.check(isCompoundFile(await fileBytes(xabs)), "the file is still an .xls");
      s.check((await a1()).numFormat.includes("₫") && bare(await text()) === "1₫", `A1 shows "${await text()}" with ${(await a1()).numFormat}`);
      await pickNumber("custom");
      const dlg = await testId("canvas-numfmt-dialog", document, 4000);
      const input = byTestId("canvas-numfmt-input", dlg) as HTMLInputElement;
      input.value = '0.00 "x"';
      input.dispatchEvent(new Event("input", { bubbles: true }));
      await sleep(300);
      const preview = await waitFor(() => byTestId("canvas-numfmt-text", dlg)?.textContent ?? null, "the live preview", 4000);
      s.check(bare(preview) === "100x", `the preview shows A1 under the code: "${preview}"`);
      await wrote("typed code", async () => press("Enter", {}, input));
      s.check(isCompoundFile(await fileBytes(xabs)), "still an .xls after the typed code");
      s.check((await a1()).numFormat === '0.00 "x"' && bare(await text()) === "100x", `A1 shows "${await text()}" with ${(await a1()).numFormat}`);
      await undo("undo typed code");
      await undo("undo dong");
      s.check(sameBytes(before, await fileBytes(xabs)), "two ⌘Z give back the .xls byte for byte");
    });

    await h.step("x-edit-core-8", "Số General dài trong cột hẹp, kéo rộng hiện thêm chữ số", "Mở lại BCTC.xlsx, gõ =1/7 vào E2 và 123456789012 vào E3 (cột rộng mặc định): E2 hiện 0,1428571 (làm tròn vừa cột), E3 hiện 1,23E+11 như Excel; kéo rộng cột E: E2 hiện 0,142857143 và E3 1,23457E+11; ba lần ⌘Z trả file về từng byte.", async (s) => {
      await openFromTree(FILE);
      await waitFor(() => grid().sheet?.() === SHEET || null, "BCTC.xlsx on screen", 15_000);
      const before = await fileBytes(abs);
      const shown = async () => {
        const t = await displayed(on(FILE, SHEET), 1, 4, 2, 1);
        return [t.get("E2")?.text ?? "", t.get("E3")?.text ?? ""];
      };
      await typeIn(1, 4, "=1/7");
      await typeIn(2, 4, "123456789012");
      const [h2, h3] = await shown();
      s.check(/^0[.,]14285\d{0,3}$/.test(h2) && h2.length <= 9, `E2 shows ${h2} in the default column`);
      s.check(/^1[.,]2\d?E\+11$/.test(h3), `E3 shows ${h3} in the default column`);
      const x = colEdgeX(4);
      await wrote("widen E", () => drag(grid().el, x, headerY(), x + 80, headerY(), 4));
      const [w2, w3] = await shown();
      s.check(/^0[.,]142857143$/.test(w2), `E2 shows ${w2} once column E is wider`);
      s.check(/^1[.,]23457E\+11$/.test(w3), `E3 shows ${w3} once column E is wider`);
      await undo("undo widen");
      await undo("undo E3");
      await undo("undo E2");
      s.check(sameBytes(before, await fileBytes(abs)), "three ⌘Z give back the file byte for byte");
    });
    await h.step("x-edit-core-9", "Gõ tiếng Việt bằng bộ gõ (Telex) trong ô", "Chọn ô E5 (trống), phím F2 mở ô sửa, gõ Vieejt bằng bộ gõ Telex: ô sửa hiện chữ đang gõ (V, Vi, Vie, Viê, Việ, Việt) và không mất focus; Enter ghi đúng \"Việt\", không lặp hay mất chữ; ⌘Z trả file về từng byte.", async (s) => {
      await openFromTree(FILE);
      await waitFor(() => grid().sheet?.() === SHEET || null, "BCTC.xlsx on screen", 15_000);
      const WORD = "Việt".normalize("NFC");
      const before = await fileBytes(abs);
      await clickCell(4, 4);
      const prev = version();
      await gridKey("F2");
      const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
      await waitFor(() => (document.activeElement === ed ? true : null), "the cell editor has the focus", 3000);
      s.check(ed.value === "", `the editor opens empty on E5 ("${ed.value}")`);
      const lost: string[] = [];
      const drift: string[] = [];
      await imeIntoEditor(ed, ["V", "Vi", "Vie", "Viê", "Việ", WORD], (marked) => {
        if (document.activeElement !== ed || !ed.isConnected) lost.push(marked);
        if (ed.value !== marked) drift.push(`${marked} → ${ed.value}`);
      });
      s.check(lost.length === 0, `the editor kept the focus through the composition${lost.length ? ` (lost at ${lost.join(", ")})` : ""}`);
      s.check(drift.length === 0, `the editor shows the marked text at each step${drift.length ? ` (${drift.join("; ")})` : ""}`);
      s.check(byTestId("canvas-cell-editor", document) === ed && document.activeElement === ed, "after compositionend the same editor is open and focused");
      s.check(ed.value === WORD, `the editor holds "${ed.value}" after the composition`);
      press("Enter", {}, ed);
      await settle(prev, "the composed word");
      const t = (await texts(4, 4, 1, 1)).get("E5")?.text ?? "";
      s.check(t.normalize("NFC") === WORD && [...t].length === [...WORD].length, `E5 = "${t}" (${[...t].length} characters), the word written once`);
      await undo("undo the composed word");
      s.check(sameBytes(before, await fileBytes(abs)), "⌘Z gives back the file byte for byte");
    });

    await h.step("x-edit-core-10", "Delete trên nhiều vùng chọn", "Kéo chọn C2:D3, giữ ⌘ và bấm thêm ô C5, nhấn Delete: cả C2:D3 và C5 đều trống, các ô bên cạnh giữ nguyên; một lần ⌘Z trả file về từng byte.", async (s) => {
      await openFromTree(FILE);
      await waitFor(() => grid().sheet?.() === SHEET || null, "BCTC.xlsx on screen", 15_000);
      const before = await fileBytes(abs);
      const filled = async () => {
        const t = await displayed(on(FILE, SHEET), 1, 2, 4, 2);
        return ["C2", "D2", "C3", "D3", "C4", "D4", "C5", "D5"].filter((ref) => t.get(ref)?.text);
      };
      const start = await filled();
      s.check(["C2", "D2", "C3", "D3", "C5"].every((ref) => start.includes(ref)), `cells with a value: ${start.join(", ")}`);
      await dragCells(1, 2, 2, 3);
      const p = cellPoint(4, 2);
      clickAt(p.x, p.y, { meta: true }, grid().el);
      await frames(2);
      await wrote("Delete on two ranges", () => gridKey("Delete"));
      const left = await filled();
      s.check(left.join() === start.filter((ref) => ["C4", "D4", "D5"].includes(ref)).join(), `left after Delete: ${left.join(", ")}`);
      await undo("undo Delete");
      s.check(sameBytes(before, await fileBytes(abs)), "one ⌘Z gives back the file byte for byte");
    });
  },
};

export default scenario;
