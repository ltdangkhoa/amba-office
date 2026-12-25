/**
 * "Vùng tràn 3: IFERROR(FILTER), mảng trong SUM, lỗi từng ô": a dynamic array
 * wrapped in IFERROR spills like FILTER (and falls back to one value when nothing matches),
 * aggregates read array arithmetic (`SUM(E1:E3*2)`), and an error element stays in its own
 * cell of the spill. Against the real app on the synthetic `spill2-xlsx` (sheet "Grid", text in
 * A1:C20): numbers are typed into E1:E3, the formulas through the cell editor, and the values
 * are read from the grid's own cells and the saved file's XML.
 */
import { byTestId, press, sleep, testId, waitFor } from "../dom";
import { openFromTree, projectWith, zipPart } from "../files";
import { a1, clickCell, grid, settle, version } from "../grid";
import type { Harness } from "../harness";
import type { Scenario } from "../scenario";

const XLSX = "desk/Spill3.xlsx";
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

/** Rows 1–4 of a column as the grid shows them, once the first `want.length` match. */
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
  ref: "x-spill-3",
  title: "Vùng tràn 3: IFERROR(FILTER), mảng trong SUM, lỗi từng ô",
  async run(h: Harness) {
    const p = await projectWith(h, "Spill 3 QA", [["spill2-xlsx", XLSX]]);
    const abs = p.abs(XLSX);

    const filtered = await h.step(
      "sp3-1",
      "IFERROR(FILTER(…)) tràn như FILTER, không có gì thì hiện chữ thay thế",
      "Mở Spill3.xlsx, gõ 1, 0, 4 vào E1:E3. Ô G1 gõ =IFERROR(FILTER(E1:E3,E1:E3>0),\"none\"): G1 hiện 1, G2 hiện 4, G3 trống; file lưu G1 là mảng động (t=\"array\" ref=\"G1:G2\", cm). Ô H1 gõ =IFERROR(FILTER(E1:E3,E1:E3>100),\"none\"): H1 hiện none.",
      async (s) => {
        await openFromTree(XLSX);
        await testId("canvas-sheet-viewer", document, 20_000);
        await waitFor(() => version(), "the sheet layout", 20_000);
        for (const [i, v] of ["1", "0", "4"].entries()) await typeInto(i, COL_E, v);
        await typeInto(0, COL_G, '=IFERROR(FILTER(E1:E3,E1:E3>0),"none")');
        const g = await columnShows(COL_G, ["1", "4", ""]);
        s.check(g.join(",") === "1,4,", `G1:G3 show ${JSON.stringify(g)}`);
        const x = await cellXml(abs, "G1");
        s.check(/cm="/.test(x.attrs) && x.inner.includes('t="array" ref="G1:G2"'), `G1 is stored as a dynamic array: ${x.attrs} ${x.inner.slice(0, 120)}`);
        s.check(x.inner.includes("_xlfn._xlws.FILTER("), `FILTER carries its prefix: ${x.inner.slice(0, 120)}`);
        await typeInto(0, COL_H, '=IFERROR(FILTER(E1:E3,E1:E3>100),"none")');
        s.check((await shows(0, COL_H, "none")) === "none", `H1 shows "${shown(0, COL_H)}"`);
        await s.shot();
      },
    );
    if (!filtered) {
      for (const [id, short] of [
        ["sp3-2", "Mảng tính toán tràn ô và đọc được trong SUM/MAX"],
        ["sp3-3", "Lỗi của từng phần tử nằm đúng ô, IFERROR thay từng ô"],
      ]) {
        h.skip(id, short, "", "skipped: sp3-1 failed");
      }
      return;
    }

    await h.step(
      "sp3-2",
      "Mảng tính toán tràn ô và đọc được trong SUM/MAX",
      "Ô I1 gõ =E1:E3*2: I1:I3 hiện 2, 0, 8. Ô J1 gõ =SUM(E1:E3*2) hiện 10; J2 gõ =MAX(E1:E3*3) hiện 12; J3 gõ =COUNT(E1:E3*2) hiện 3.",
      async (s) => {
        await typeInto(0, COL_I, "=E1:E3*2");
        const i = await columnShows(COL_I, ["2", "0", "8"]);
        s.check(i.join(",") === "2,0,8", `I1:I3 show ${JSON.stringify(i)}`);
        await typeInto(0, COL_J, "=SUM(E1:E3*2)");
        s.check((await shows(0, COL_J, "10")) === "10", `J1 shows "${shown(0, COL_J)}"`);
        await typeInto(1, COL_J, "=MAX(E1:E3*3)");
        s.check((await shows(1, COL_J, "12")) === "12", `J2 shows "${shown(1, COL_J)}"`);
        await typeInto(2, COL_J, "=COUNT(E1:E3*2)");
        s.check((await shows(2, COL_J, "3")) === "3", `J3 shows "${shown(2, COL_J)}"`);
        await s.shot();
      },
    );

    await h.step(
      "sp3-3",
      "Lỗi của từng phần tử nằm đúng ô, IFERROR thay từng ô",
      "Ô K1 gõ =IFERROR(10/E1:E3,\"x\"): K1:K3 hiện 10, x, 2.5. Ô L1 gõ =10/E1:E3: L2 hiện #DIV/0! (file lưu t=\"e\"), L1 và L3 hiện 10 và 2.5.",
      async (s) => {
        await typeInto(0, COL_K, '=IFERROR(10/E1:E3,"x")');
        const k = await columnShows(COL_K, ["10", "x", "2.5"]);
        s.check(k.join(",") === "10,x,2.5", `K1:K3 show ${JSON.stringify(k)}`);
        await typeInto(0, COL_L, "=10/E1:E3");
        const l = await columnShows(COL_L, ["10", "#DIV/0!", "2.5"]);
        s.check(l.join(",") === "10,#DIV/0!,2.5", `L1:L3 show ${JSON.stringify(l)}`);
        const x = await cellXml(abs, "L2");
        s.check(/t="e"/.test(x.attrs) && x.inner.includes("<v>#DIV/0!</v>"), `L2 stores the error: ${x.attrs} ${x.inner}`);
        await s.shot();
      },
    );
  },
};

export default scenario;
