/**
 * Cut and paste through the real grid (⌘X, pick a cell, ⌘V) moves cells like
 * Excel: every formula, on any sheet, and the defined name that referenced the moved cells
 * follow them, values recalculate, ⌘Z restores the file byte for byte; a cut over a hidden row
 * moves that row's cells too instead of dropping them. Synthetic `cut-refs-xlsx` (sheet "Data":
 * 100–500 in B2:B6 with row 4 hidden, C2 = B2*2, C7 = SUM(B2:B6); sheet "Tổng": A1 =
 * SUM(Data!B2:B3), A2 = Data!B2; name Tien = Data!$B$2:$B$3). Every check reads the file.
 * What moves with the cells (on "Data": a format rule on J6:J10, a validation on
 * J6:J8, a note on J7, a link on J8, a table on G1:H3, the array {=J6:J7*2} on E6:E7), and the
 * cuts Excel refuses (part of a table, part of an array) leave the file untouched.
 * A cut of part of a rule splits it in two, each anchored on its own top-left (the
 * mixed rule `$A10>B$9` on B10:C13, A10:A13 = 1, 5, 2, 6, B9 = 3, C9 = 4): the moved cells
 * light up as they did before the move.
 */
import { decodeTile } from "amba-office-render";
import { byTestId, sleep, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { clickCell, displayed, dragCells, grid, gridKey, settle, version, viewerRoot, type SheetFile } from "../grid";
import { host } from "../host";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";

const FILE = "desk/Chuyen.xlsx";

/** ⌘V with `text` on the clipboard: the native `paste` event the grid listens to. */
function pasteText(text: string) {
  const g = grid();
  g.el.focus({ preventScroll: true });
  const data = new DataTransfer();
  data.setData("text/plain", text);
  g.el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
}

const ants = () => byTestId("canvas-cut-ants", viewerRoot() as HTMLElement);

/** The formula of cell `at` in a worksheet part, without `=`; "" when it has none. */
function formulaIn(xml: string, at: string): string {
  const m = new RegExp(`<c r="${at}"[^>]*>(?:(?!</c>).)*?<f[^>]*>([^<]*)</f>`, "s").exec(xml);
  return m ? m[1].replace(/&amp;/g, "&") : "";
}

const name = (wbXml: string, n: string) => new RegExp(`<definedName name="${n}"[^>]*>([^<]*)</definedName>`).exec(wbXml)?.[1] ?? "";

async function verified(s: StepContext, abs: string, what: string) {
  const v = await officeVerify(abs);
  s.check(v.problems.length === 0, `${what}: the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
}

/** Cuts r0..r1 of `col` (to `c1`) with ⌘X, pastes at (row, col2) with ⌘V carrying `text`. */
async function cutPaste(r0: number, r1: number, col: number, row: number, col2: number, text: string, c1 = col) {
  await cutOnly(r0, col, r1, c1);
  await clickCell(row, col2);
  const prev = version();
  pasteText(text);
  await settle(prev, "the paste of the cut");
}

async function cutOnly(r0: number, c0: number, r1: number, c1: number) {
  await dragCells(r0, c0, r1, c1);
  await gridKey("x", { meta: true });
  await waitFor(() => ants(), "the marching ants", 3000);
}

/** Whether the cell (row, col) is painted bold: the style of the tile the grid paints. */
async function bold(f: SheetFile, row: number, col: number): Promise<boolean> {
  const buf = await host().tile(f, { row, col, rows: 1, cols: 1 }, "en");
  const tile = decodeTile(buf);
  const c = tile.cells.find((x) => x.row === row && x.col === col);
  return !!c && !!tile.styles[c.style]?.bold;
}

const notice = () => byTestId("canvas-notice", viewerRoot() as HTMLElement)?.textContent?.trim() ?? "";

/** The block r0..r1 × c0..c1 as the grid's copy writes it (tabs and newlines). */
async function blockText(f: SheetFile, r0: number, c0: number, r1: number, c1: number) {
  const cells = await displayed(f, r0, c0, r1 - r0 + 1, c1 - c0 + 1);
  const rows: string[] = [];
  for (let r = r0; r <= r1; r++) {
    const line: string[] = [];
    for (let c = c0; c <= c1; c++) line.push(cells.get(`${String.fromCharCode(65 + c)}${r + 1}`)?.text ?? "");
    rows.push(line.join("\t"));
  }
  return rows.join("\n");
}

const scenario: Scenario = {
  ref: "x-cut-refs",
  title: "Cut and paste re-points formulas, names and other sheets; hidden rows move too",
  async run(h: Harness) {
    const p = await projectWith(h, "Cut refs QA", [["cut-refs-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const data: SheetFile = { projectId: p.project.id, path: FILE, sheet: "Data" };
    const total: SheetFile = { projectId: p.project.id, path: FILE, sheet: "Tổng" };
    const text = async (f: SheetFile, r: number, c: number) => (await displayed(f, r, c, 1, 1)).get(`${String.fromCharCode(65 + c)}${r + 1}`)?.text ?? "";

    const moved = await h.step(
      "x-cut-refs-1",
      "Cắt B2:B3, dán vào F2: công thức và tên đi theo, hoàn tác",
      "Mở Chuyen.xlsx, chọn B2:B3, ⌘X, chọn F2 và ⌘V: C2 thành =F2*2, Tổng!A1 thành =SUM(Data!F2:F3), Tổng!A2 thành =Data!F2, tên Tien trỏ tới Data!$F$2:$F$3, C7 =SUM(B2:B6) giữ nguyên; giá trị C2 = 200, Tổng!A1 = 300; ⌘Z trả file về đúng như trước.",
      async (s) => {
        await openFromTree(FILE);
        await waitFor(() => byTestId("canvas-sheet-viewer"), "the viewer", 20_000);
        await waitFor(() => version(), "the sheet layout", 20_000);
        const before = await fileBytes(abs);
        await cutPaste(1, 2, 1, 1, 5, "100\n200");
        const sheet = (await zipPart(abs, "xl/worksheets/sheet1.xml")) ?? "";
        const tong = (await zipPart(abs, "xl/worksheets/sheet2.xml")) ?? "";
        const wb = (await zipPart(abs, "xl/workbook.xml")) ?? "";
        s.check(formulaIn(sheet, "C2") === "F2*2", `C2 = ${formulaIn(sheet, "C2")}`);
        s.check(formulaIn(sheet, "C7") === "SUM(B2:B6)", `C7 (partial overlap) = ${formulaIn(sheet, "C7")}`);
        s.check(formulaIn(tong, "A1") === "SUM(Data!F2:F3)", `Tổng!A1 = ${formulaIn(tong, "A1")}`);
        s.check(formulaIn(tong, "A2") === "Data!F2", `Tổng!A2 = ${formulaIn(tong, "A2")}`);
        s.check(name(wb, "Tien") === "Data!$F$2:$F$3", `Tien = ${name(wb, "Tien")}`);
        s.check((await text(data, 1, 5)) === "100" && (await text(data, 2, 5)) === "200", "F2:F3 hold 100 and 200");
        s.check((await text(data, 1, 1)) === "" && (await text(data, 2, 1)) === "", "B2:B3 are empty");
        s.check((await text(data, 1, 2)) === "200", `C2 reads ${await text(data, 1, 2)}`);
        s.check((await text(total, 0, 0)) === "300", `Tổng!A1 reads ${await text(total, 0, 0)}`);
        s.check((await text(data, 6, 2)) === "1,200" || (await text(data, 6, 2)) === "1200", `C7 reads ${await text(data, 6, 2)} (B4:B6 left)`);
        await verified(s, abs, "after the move");
        const prev = version();
        await gridKey("z", { meta: true });
        await settle(prev, "the undo");
        await sleep(100);
        s.check(sameBytes(await fileBytes(abs), before), "⌘Z restores the file byte for byte");
        s.check((await text(data, 1, 1)) === "100", "B2 reads 100 again");
      },
    );
    if (!moved) {
      h.skip("x-cut-refs-2", "x-cut-refs-2", "", "skipped: step x-cut-refs-1 failed");
      return;
    }

    await h.step(
      "x-cut-refs-2",
      "Cắt B3:B5 có dòng 4 bị ẩn, dán vào H10: dòng ẩn đi theo",
      "Chọn B3:B5 (dòng 4 đang ẩn), ⌘X, chọn H10 và ⌘V: H10:H12 là 200, 300, 400 (300 của dòng ẩn không mất), B3:B5 trống, C7 vẫn =SUM(B2:B6); ⌘Z trả về.",
      async (s) => {
        const before = await fileBytes(abs);
        await cutPaste(2, 4, 1, 9, 7, "200\n300\n400");
        s.check((await text(data, 9, 7)) === "200" && (await text(data, 10, 7)) === "300" && (await text(data, 11, 7)) === "400", "H10:H12 hold 200, 300, 400");
        s.check((await text(data, 3, 1)) === "", "the hidden B4 was moved, not left behind");
        const sheet = (await zipPart(abs, "xl/worksheets/sheet1.xml")) ?? "";
        s.check(formulaIn(sheet, "C7") === "SUM(B2:B6)", `C7 = ${formulaIn(sheet, "C7")}`);
        await verified(s, abs, "after the move over a hidden row");
        const prev = version();
        await gridKey("z", { meta: true });
        await settle(prev, "the undo");
        await sleep(100);
        s.check(sameBytes(await fileBytes(abs), before), "⌘Z restores the file byte for byte");
      },
    );

    await h.step(
      "x-cut-refs-3",
      "Cắt J6:J8 có định dạng, ghi chú, liên kết, dán vào L6: tất cả đi theo",
      "Chọn J6:J8, ⌘X, chọn L6 và ⌘V: quy tắc định dạng có điều kiện áp dụng cho J9:J10 và L6:L8 (công thức J9>1), kiểm tra dữ liệu ở L6:L8, ghi chú ở L7, liên kết ở L8, mảng E6:E7 thành {=L6:L7*2}; ⌘Z trả file về đúng như trước.",
      async (s) => {
        const before = await fileBytes(abs);
        await cutPaste(5, 7, 9, 5, 11, await blockText(data, 5, 9, 7, 9));
        const sheet = (await zipPart(abs, "xl/worksheets/sheet1.xml")) ?? "";
        const notes = (await zipPart(abs, "xl/comments1.xml")) ?? "";
        s.check(sheet.includes('<conditionalFormatting sqref="J9:J10">'), "the format rule left behind covers J9:J10");
        s.check(sheet.includes("<formula>J9&gt;1</formula>"), "the rule is re-anchored on J9");
        s.check(sheet.includes('<conditionalFormatting sqref="L6:L8">') && sheet.includes("<formula>L6&gt;1</formula>"), "the moved part is its own rule on L6:L8 (L6>1)");
        s.check(/<dataValidation [^>]*sqref="L6:L8"/.test(sheet), "the validation moved to L6:L8");
        s.check(notes.includes('ref="L7"'), "the note moved to L7");
        s.check(sheet.includes('<hyperlink ref="L8"'), "the link moved to L8");
        s.check(formulaIn(sheet, "E6") === "L6:L7*2", `the array reads ${formulaIn(sheet, "E6")}`);
        s.check((await text(data, 6, 11)) === "2", "L7 holds 2");
        await verified(s, abs, "after the move with objects");
        const prev = version();
        await gridKey("z", { meta: true });
        await settle(prev, "the undo");
        await sleep(100);
        s.check(sameBytes(await fileBytes(abs), before), "⌘Z restores the file byte for byte");
      },
    );

    await h.step(
      "x-cut-refs-4",
      "Cắt cả bảng G1:H3 dán vào G6; cắt một phần bảng hay mảng thì bị từ chối",
      "Chọn G1:H3 (cả bảng), ⌘X, chọn G6 và ⌘V: bảng nằm ở G6:H8; ⌘Z trả về. Cắt riêng G2 (một phần bảng) rồi dán vào L10: thông báo không thể chuyển một phần của bảng, file không đổi. Cắt riêng E7 (một phần mảng) rồi dán vào L12: thông báo không thể thay đổi một phần của mảng, file không đổi.",
      async (s) => {
        const before = await fileBytes(abs);
        await cutPaste(0, 2, 6, 5, 6, await blockText(data, 0, 6, 2, 7), 7);
        const table = (await zipPart(abs, "xl/tables/table1.xml")) ?? "";
        s.check(/<table [^>]*ref="G6:H8"/.test(table), "the table moved to G6:H8");
        await verified(s, abs, "after the table moved");
        let prev = version();
        await gridKey("z", { meta: true });
        await settle(prev, "the undo");
        await sleep(100);
        s.check(sameBytes(await fileBytes(abs), before), "⌘Z restores the file byte for byte");
        for (const [r, c, row, what, said] of [
          [1, 6, 9, "part of the table", "canvas_cut_refused_table"],
          [6, 4, 11, "part of the array", "canvas_cut_refused_array"],
        ] as const) {
          const t = await blockText(data, r, c, r, c);
          await cutOnly(r, c, r, c);
          await clickCell(row, 11);
          prev = version();
          pasteText(t);
          await waitFor(() => host().texts(said).some((text) => notice().includes(text)), `the notice for ${what}`, 5000);
          s.check(true, `the notice reads "${notice()}"`);
          await sleep(200);
          s.check(version() === prev && sameBytes(await fileBytes(abs), before), `${what}: the file is untouched`);
          await gridKey("Escape");
        }
      },
    );

    await h.step(
      "x-cut-refs-5",
      "Cắt một phần vùng định dạng có điều kiện ($A10>B$9): ô chuyển đi vẫn tô đậm đúng",
      "Quy tắc =$A10>B$9 (in đậm) trên B10:C13, A10:A13 = 1, 5, 2, 6, B9 = 3, C9 = 4: B11:C11 và B13:C13 đậm. Chọn A12:C13, ⌘X, chọn E15 và ⌘V: F16:G16 (trước là B13:C13) vẫn đậm, F15:G15 không; B11:C11 vẫn đậm; file có hai quy tắc B10:C11 và F15:G16 ($E15>B$9); ⌘Z trả file về đúng như trước.",
      async (s) => {
        const before = await fileBytes(abs);
        s.check((await bold(data, 12, 1)) && (await bold(data, 12, 2)) && !(await bold(data, 11, 1)), "before: B13:C13 bold, B12 not");
        await cutPaste(11, 12, 0, 14, 4, await blockText(data, 11, 0, 12, 2), 2);
        const sheet = (await zipPart(abs, "xl/worksheets/sheet1.xml")) ?? "";
        s.check(sheet.includes('<conditionalFormatting sqref="B10:C11">'), "the rule left behind covers B10:C11");
        s.check(sheet.includes('<conditionalFormatting sqref="F15:G16">') && sheet.includes("<formula>$E15&gt;B$9</formula>"), "the moved part is its own rule on F15:G16 ($E15>B$9)");
        s.check((await bold(data, 15, 5)) && (await bold(data, 15, 6)), "F16:G16 (6 > 3, 6 > 4) are bold after the move");
        s.check(!(await bold(data, 14, 5)) && !(await bold(data, 14, 6)), "F15:G15 (2) are not bold");
        s.check((await bold(data, 10, 1)) && (await bold(data, 10, 2)) && !(await bold(data, 9, 1)), "B11:C11 still bold, B10 not");
        await verified(s, abs, "after the partial move of a rule");
        const prev = version();
        await gridKey("z", { meta: true });
        await settle(prev, "the undo");
        await sleep(100);
        s.check(sameBytes(await fileBytes(abs), before), "⌘Z restores the file byte for byte");
      },
    );
  },
};

export default scenario;
