/**
 * "Vùng tràn 4: TRUE/FALSE trong mảng, hàm một giá trị trên mảng, lỗi trong
 * FILTER/SORT, IFERROR(XLOOKUP)": `SUM(E1:E3>1)` is 0 as in Excel (`--` counts), `ROUND`
 * over a range spills, `SORT`/`FILTER` keep an error in its own cell, and a one-cell
 * `IFERROR(XLOOKUP(…))` is saved as a dynamic array. Against the real app on the synthetic
 * `spill2-xlsx` (sheet "Grid", text in A1:C20): numbers are typed into E1:E4, the formulas
 * through the cell editor, and the values are read from the grid's own cells (decimal comma
 * in the Vietnamese UI) and the saved file's XML.
 */
import { byTestId, press, sleep, testId, waitFor } from "../dom";
import { openFromTree, projectWith, zipPart } from "../files";
import { a1, clickCell, grid, settle, version } from "../grid";
import type { Harness } from "../harness";
import type { Scenario } from "../scenario";

const XLSX = "desk/Spill4.xlsx";
const COL_E = 4;
const COL_G = 6;
const COL_H = 7;
const COL_I = 8;
const COL_J = 9;
const COL_K = 10;
const COL_L = 11;

/** Types `text` into a cell through the editor and presses Enter. */
async function typeInto(row: number, col: number, text: string) {
  await clickCell(row, col);
  const prev = version();
  press(text.charAt(0), {}, grid().el);
  const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
  ed.value = text;
  ed.dispatchEvent(new Event("input", { bubbles: true }));
  await sleep(100);
  press("Enter", {}, ed);
  await settle(prev, `typing into ${a1(row, col)}`);
  await waitFor(() => !byTestId("canvas-cell-editor"), "the editor to close", 5000).catch(() => {});
}

/** The text the grid shows, with a decimal comma (Vietnamese UI) read as a point. */
const shown = (row: number, col: number): string | null => grid().cellAt?.(row, col)?.cell.text?.replace(/^(-?\d+),(\d+)$/, "$1.$2") ?? null;

/** Waits until the grid shows `want` in the cell; the last text shown ("" when empty). */
async function shows(row: number, col: number, want: string): Promise<string> {
  await waitFor(() => ((shown(row, col) ?? "") === want ? true : null), `${a1(row, col)} to show "${want}"`, 8000).catch(() => {});
  return shown(row, col) ?? "";
}

/** The first rows of a column as the grid shows them, once each matches `want`. */
async function columnShows(col: number, want: string[]): Promise<string[]> {
  for (const [i, w] of want.entries()) await shows(i, col, w);
  return want.map((_, i) => shown(i, col) ?? "");
}

/** The raw `<c>` of a cell in the saved file: its attributes and inner XML. */
async function cellXml(abs: string, ref: string): Promise<{ attrs: string; inner: string }> {
  const xml = (await zipPart(abs, "xl/worksheets/sheet1.xml")) ?? "";
  const m = xml.match(new RegExp(`<c r="${ref}"([^>]*?)(?:/>|>([\\s\\S]*?)</c>)`));
  return { attrs: m?.[1] ?? "", inner: m?.[2] ?? "" };
}

const scenario: Scenario = {
  ref: "x-spill-4",
  title: "Vùng tràn 4: TRUE/FALSE trong mảng, ROUND trên mảng, lỗi trong SORT/FILTER, IFERROR(XLOOKUP)",
  async run(h: Harness) {
    const p = await projectWith(h, "Spill 4 QA", [["spill2-xlsx", XLSX]]);
    const abs = p.abs(XLSX);

    const logicals = await h.step(
      "sp4-1",
      "SUM bỏ qua TRUE/FALSE của phép so sánh, -- thì đếm",
      "Mở Spill4.xlsx, gõ 1, 2, 3 vào E1:E3. G1 gõ =SUM(E1:E3>1) hiện 0 (như Excel); G2 gõ =SUM(--(E1:E3>1)) hiện 2; G3 gõ =SUMPRODUCT(E1:E3>1) hiện 0.",
      async (s) => {
        await openFromTree(XLSX);
        await testId("canvas-sheet-viewer", document, 20_000);
        await waitFor(() => version(), "the sheet layout", 20_000);
        for (const [i, v] of ["1", "2", "3"].entries()) await typeInto(i, COL_E, v);
        await typeInto(0, COL_G, "=SUM(E1:E3>1)");
        await typeInto(1, COL_G, "=SUM(--(E1:E3>1))");
        await typeInto(2, COL_G, "=SUMPRODUCT(E1:E3>1)");
        const g = await columnShows(COL_G, ["0", "2", "0"]);
        s.check(g.join(",") === "0,2,0", `G1:G3 show ${JSON.stringify(g)}`);
        await s.shot();
      },
    );
    if (!logicals) {
      for (const [id, short] of [
        ["sp4-2", "ROUND trên một vùng tràn từng ô, trong SUM thì cộng từng ô"],
        ["sp4-3", "SORT/FILTER giữ lỗi ở đúng phần tử"],
        ["sp4-4", "IFERROR(XLOOKUP) một ô được lưu là mảng động"],
      ]) {
        h.skip(id, short, "", "skipped: sp4-1 failed");
      }
      return;
    }

    await h.step(
      "sp4-2",
      "ROUND trên một vùng tràn từng ô, trong SUM thì cộng từng ô",
      "H1 gõ =ROUND(E1:E3/3,1): H1:H3 hiện 0,3; 0,7; 1. I1 gõ =SUM(ROUND(E1:E3/3,0)) hiện 2.",
      async (s) => {
        await typeInto(0, COL_H, "=ROUND(E1:E3/3,1)");
        const hc = await columnShows(COL_H, ["0.3", "0.7", "1"]);
        s.check(hc.join(",") === "0.3,0.7,1", `H1:H3 show ${JSON.stringify(hc)}`);
        await typeInto(0, COL_I, "=SUM(ROUND(E1:E3/3,0))");
        s.check((await shows(0, COL_I, "2")) === "2", `I1 shows "${shown(0, COL_I)}"`);
        await s.shot();
      },
    );

    await h.step(
      "sp4-3",
      "SORT/FILTER giữ lỗi ở đúng phần tử",
      "E4 gõ 0. J1 gõ =SORT(12/E1:E4): J1:J4 hiện 4, 6, 12, #DIV/0! (lỗi xếp cuối). K1 gõ =FILTER(12/E1:E4,E1:E4<>2): K1:K3 hiện 12, 4, #DIV/0!.",
      async (s) => {
        await typeInto(3, COL_E, "0");
        await typeInto(0, COL_J, "=SORT(12/E1:E4)");
        const j = await columnShows(COL_J, ["4", "6", "12", "#DIV/0!"]);
        s.check(j.join(",") === "4,6,12,#DIV/0!", `J1:J4 show ${JSON.stringify(j)}`);
        await typeInto(0, COL_K, "=FILTER(12/E1:E4,E1:E4<>2)");
        const k = await columnShows(COL_K, ["12", "4", "#DIV/0!"]);
        s.check(k.join(",") === "12,4,#DIV/0!", `K1:K3 show ${JSON.stringify(k)}`);
        await s.shot();
      },
    );

    await h.step(
      "sp4-4",
      "IFERROR(XLOOKUP) một ô được lưu là mảng động",
      "L1 gõ =IFERROR(XLOOKUP(2,E1:E3,E1:E3*10),\"-\") hiện 20, file lưu L1 là mảng động (t=\"array\" ref=\"L1\", cm). L2 gõ =IFERROR(XLOOKUP(9,E1:E3,E1:E3),\"-\") hiện -.",
      async (s) => {
        await typeInto(0, COL_L, '=IFERROR(XLOOKUP(2,E1:E3,E1:E3*10),"-")');
        s.check((await shows(0, COL_L, "20")) === "20", `L1 shows "${shown(0, COL_L)}"`);
        const x = await cellXml(abs, "L1");
        s.check(/cm="/.test(x.attrs) && x.inner.includes('t="array" ref="L1"'), `L1 is stored as a dynamic array: ${x.attrs} ${x.inner.slice(0, 120)}`);
        await typeInto(1, COL_L, '=IFERROR(XLOOKUP(9,E1:E3,E1:E3),"-")');
        s.check((await shows(1, COL_L, "-")) === "-", `L2 shows "${shown(1, COL_L)}"`);
        await s.shot();
      },
    );
  },
};

export default scenario;
