/**
 * "hàm lỗi, XOR, EXACT, IS* trên mảng, tiêu chí logic": ISERROR/ISERR/ISNA tell the
 * kind of error, an IS* test spills per element, XOR and EXACT answer logicals saved as
 * `t="b"`, and COUNTIF/SUMIF/MAXIFS/MINIFS take TRUE/FALSE criteria with `>`/`<`. Against the
 * real app on the synthetic `spill2-xlsx` (sheet "Grid", text in A1:C20): values and formulas
 * go into E:P through the cell editor; results are read from the grid's own cells and the
 * saved file's XML.
 */
import { byTestId, press, sleep, testId, waitFor } from "../dom";
import { officeVerify, openFromTree, projectWith, zipPart } from "../files";
import { a1, clickCell, grid, settle, version } from "../grid";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";

const XLSX = "desk/Fn.xlsx";
const COL_E = 4;
const COL_G = 6;
const COL_I = 8;
const COL_K = 10;
const COL_M = 3;
const COL_N = 5;
const COL_P = 7;
const COL_LAST = 12;
const COL_O = 14;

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

/** Types each of `texts` into column `col` from row 0 (an empty text skips the row). */
async function typeColumn(col: number, texts: string[]) {
  for (const [i, t] of texts.entries()) if (t) await typeInto(i, col, t);
}

const shown = (row: number, col: number): string => grid().cellAt?.(row, col)?.cell.text ?? "";

/** Waits until the grid shows `want` in the cell; the last text shown. */
async function shows(row: number, col: number, want: string): Promise<string> {
  await waitFor(() => (shown(row, col) === want ? true : null), `${a1(row, col)} to show "${want}"`, 8000).catch(() => {});
  return shown(row, col);
}

async function columnShows(col: number, want: string[]): Promise<string[]> {
  for (const [i, w] of want.entries()) await shows(i, col, w);
  return want.map((_, i) => shown(i, col));
}

/** The raw `<c>` of a cell in the saved file: its attributes and inner XML. */
async function cellXml(abs: string, ref: string): Promise<{ attrs: string; inner: string }> {
  const xml = (await zipPart(abs, "xl/worksheets/sheet1.xml")) ?? "";
  const m = xml.match(new RegExp(`<c r="${ref}"([^>]*?)(?:/>|>([\\s\\S]*?)</c>)`));
  return { attrs: m?.[1] ?? "", inner: m?.[2] ?? "" };
}

async function verified(s: StepContext, abs: string, what: string) {
  const v = await officeVerify(abs);
  s.check(v.problems.length === 0, `${what}: the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
}

const scenario: Scenario = {
  ref: "x-fn",
  title: "ISERROR/ISNA/ISERR, XOR, EXACT, IS* trên mảng, tiêu chí TRUE/FALSE, MAXIFS/MINIFS, tách chuỗi, ghép vùng",
  async run(h: Harness) {
    const p = await projectWith(h, "Fn QA", [["spill2-xlsx", XLSX]]);
    const abs = p.abs(XLSX);

    const first = await h.step(
      "xf-1",
      "ISERROR/ISERR/ISNA, IS* tràn theo từng ô",
      'Mở Fn.xlsx, E1:E5 = 1, =1/0, x, trống, =MATCH("zz",E1:E1,0) (#N/A). G1 gõ =ISERROR(E1:E5) tràn G1:G5 = FALSE, TRUE, FALSE, FALSE, TRUE; I1 =ISNA(E5) TRUE, I2 =ISERR(E5) FALSE, I3 =ISERR(E2) TRUE, I4 =SUMPRODUCT(--ISERROR(E1:E5)) 2, I5 =SUM(--ISNUMBER(E1:E5)) 1.',
      async (s) => {
        await openFromTree(XLSX);
        await testId("canvas-sheet-viewer", document, 20_000);
        await waitFor(() => version(), "the sheet layout", 20_000);
        await typeColumn(COL_E, ["1", "=1/0", "x", "", '=MATCH("zz",E1:E1,0)']);
        await typeInto(0, COL_G, "=ISERROR(E1:E5)");
        const g = await columnShows(COL_G, ["FALSE", "TRUE", "FALSE", "FALSE", "TRUE"]);
        s.check(g.join(",") === "FALSE,TRUE,FALSE,FALSE,TRUE", `G1:G5 show ${JSON.stringify(g)}`);
        await typeColumn(COL_I, ["=ISNA(E5)", "=ISERR(E5)", "=ISERR(E2)", "=SUMPRODUCT(--ISERROR(E1:E5))", "=SUM(--ISNUMBER(E1:E5))"]);
        const i = await columnShows(COL_I, ["TRUE", "FALSE", "TRUE", "2", "1"]);
        s.check(i.join(",") === "TRUE,FALSE,TRUE,2,1", `I1:I5 show ${JSON.stringify(i)}`);
        await s.shot();
      },
    );
    if (!first) {
      for (const id of ["xf-2", "xf-3", "xf-4"]) h.skip(id, id, "", "skipped: xf-1 failed");
      return;
    }

    await h.step(
      "xf-2",
      "XOR và EXACT, kết quả lưu là ô logic",
      'K1 =XOR(TRUE,FALSE) hiện TRUE (file lưu t="b"), K2 =EXACT("a","A") hiện FALSE, K3 =EXACT("a","a") TRUE, K4 =XOR(1>0,2>1) FALSE; Office verifier không báo lỗi.',
      async (s) => {
        await typeColumn(COL_K, ["=XOR(TRUE,FALSE)", '=EXACT("a","A")', '=EXACT("a","a")', "=XOR(1>0,2>1)"]);
        const k = await columnShows(COL_K, ["TRUE", "FALSE", "TRUE", "FALSE"]);
        s.check(k.join(",") === "TRUE,FALSE,TRUE,FALSE", `K1:K4 show ${JSON.stringify(k)}`);
        const k1 = await cellXml(abs, "K1");
        s.check(/t="b"/.test(k1.attrs), `K1 caches a logical: ${k1.attrs} ${k1.inner}`);
        await verified(s, abs, "after XOR and EXACT");
        await s.shot();
      },
    );

    await h.step(
      "xf-3",
      "Tiêu chí TRUE/FALSE với >, <; MAXIFS/MINIFS",
      'D1:D5 = TRUE, FALSE, TRUE, 1, x và F1:F5 = 10..50. H1 =COUNTIF(D1:D5,">FALSE") hiện 2; H2 =SUMIF(D1:D5,TRUE,F1:F5) 40; H3 =MAXIFS(F1:F5,D1:D5,TRUE) 30; H4 =MINIFS(F1:F5,D1:D5,"<TRUE") 20; H5 =COUNTIF(D1:D5,"<>TRUE") 3.',
      async (s) => {
        await typeColumn(COL_M, ["TRUE", "FALSE", "TRUE", "1", "x"]);
        await typeColumn(COL_N, ["10", "20", "30", "40", "50"]);
        await typeColumn(COL_P, [
          '=COUNTIF(D1:D5,">FALSE")',
          "=SUMIF(D1:D5,TRUE,F1:F5)",
          "=MAXIFS(F1:F5,D1:D5,TRUE)",
          '=MINIFS(F1:F5,D1:D5,"<TRUE")',
          '=COUNTIF(D1:D5,"<>TRUE")',
        ]);
        const want = ["2", "40", "30", "20", "3"];
        const col = await columnShows(COL_P, want);
        s.check(col.join(",") === want.join(","), `H1:H5 show ${JSON.stringify(col)}`);
        await verified(s, abs, "after the criteria formulas");
        await s.shot();
      },
    );

    await h.step(
      "xf-4",
      "Tách chuỗi, lấy và ghép vùng, lãi suất, dự báo",
      'M1 =TEXTAFTER("HD-2027-015","-",-1) hiện 015, M2 =ROUND(RATE(48,-200,8000),4) 0.0077, M3 =COMBIN(8,2) 28, M4 =FORECAST(60,F1:F5,F1:F5) 60, M5 =ROUND(GEOMEAN(F1:F2),2) 14.14, M6 =AGGREGATE(14,6,F1:F5/(F1:F5<50),1) 40, M7 =LET(x,SUM(F1:F5),x/COUNT(F1:F5)+x) 180. O1 =TEXTSPLIT("a,b,c",",") tràn O1:Q1; O3 =TAKE(F1:F5,-2) tràn 40, 50; O6 =VSTACK(F1:F2,7) tràn 10, 20, 7. File lưu tên hàm có _xlfn. và Office verifier không báo lỗi.',
      async (s) => {
        await typeColumn(COL_LAST, ['=TEXTAFTER("HD-2027-015","-",-1)', "=ROUND(RATE(48,-200,8000),4)", "=COMBIN(8,2)", "=FORECAST(60,F1:F5,F1:F5)", "=ROUND(GEOMEAN(F1:F2),2)", "=AGGREGATE(14,6,F1:F5/(F1:F5<50),1)", "=LET(x,SUM(F1:F5),x/COUNT(F1:F5)+x)"]);
        const m = await columnShows(COL_LAST, ["015", "0.0077", "28", "60", "14.14", "40", "180"]);
        s.check(m.join(",") === "015,0.0077,28,60,14.14,40,180", `M1:M7 show ${JSON.stringify(m)}`);
        await typeColumn(COL_O, ['=TEXTSPLIT("a,b,c",",")', "", "=TAKE(F1:F5,-2)", "", "", "=VSTACK(F1:F2,7)"]);
        const row = [await shows(0, COL_O, "a"), await shows(0, COL_O + 1, "b"), await shows(0, COL_O + 2, "c")];
        s.check(row.join(",") === "a,b,c", `O1:Q1 show ${JSON.stringify(row)}`);
        const want = ["40", "50", "", "10", "20", "7"];
        for (const [i, w] of want.entries()) await shows(i + 2, COL_O, w);
        const o = want.map((_, i) => shown(i + 2, COL_O));
        s.check(o.join(",") === want.join(","), `O3:O8 show ${JSON.stringify(o)}`);
        const take = await cellXml(abs, "O3");
        s.check(take.inner.includes("_xlfn.TAKE(") && take.inner.includes('ref="O3:O4"'), `O3 is saved as ${take.inner}`);
        await verified(s, abs, "after the array functions");
        await s.shot();
      },
    );
  },
};

export default scenario;
