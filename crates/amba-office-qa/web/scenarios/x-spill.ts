/**
 * "Dynamic array tràn ô": a formula that returns an array (`=SEQUENCE(3)`) fills the
 * cells below its anchor like Excel 365. Against the real app on the synthetic `grid-xlsx`
 * (sheet "Grid", 20 rows × 3 columns A-C): the formula is typed through the cell editor, the
 * shown values are read from the grid's own cells, and the saved file's XML is read back (an
 * anchor `<f t="array" ref cm>` plus plain cached cells, and `xl/metadata.xml`). A cut of the whole
 * spill (⌘X, ⌘V) moves the formula with its results, and ⌘Z gives the file back.
 */
import { byTestId, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { a1, clickCell, dragCells, grid, gridKey, settle, version, viewerRoot } from "../grid";
import type { Harness } from "../harness";
import type { Scenario } from "../scenario";

const XLSX = "desk/Grid.xlsx";
const ANCHOR_ROW = 1;
const COL_E = 4;
const COL_G = 6;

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

/** Clears a cell with the Delete key. */
async function clearCell(row: number, col: number) {
  await clickCell(row, col);
  const prev = version();
  press("Delete", {}, grid().el);
  await settle(prev, `clearing ${a1(row, col)}`);
}

/** The text the grid shows in a cell. */
const shown = (row: number, col: number): string | null => grid().cellAt?.(row, col)?.cell.text ?? null;

/** Waits until the grid shows `want` in the cell; the last text shown. */
async function shows(row: number, col: number, want: string | null): Promise<string | null> {
  await waitFor(() => (shown(row, col) || null) === want, `${a1(row, col)} to show "${want}"`, 8000).catch(() => {});
  return shown(row, col) || null;
}

/** Rows 2 to 4 of a column as the grid shows them. */
const column = (col = COL_E) => [0, 1, 2].map((i) => shown(ANCHOR_ROW + i, col) || null);

/** ⌘V with `text` on the clipboard: the native `paste` event the grid listens to. */
function pasteText(text: string) {
  const g = grid();
  g.el.focus({ preventScroll: true });
  const data = new DataTransfer();
  data.setData("text/plain", text);
  g.el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
}

/** The raw `<c>` of a cell in the saved file: its attributes and inner XML. */
async function cellXml(abs: string, ref: string): Promise<{ attrs: string; inner: string }> {
  const xml = (await zipPart(abs, "xl/worksheets/sheet1.xml")) ?? "";
  const m = xml.match(new RegExp(`<c r="${ref}"([^>]*?)(?:/>|>([\\s\\S]*?)</c>)`));
  return { attrs: m?.[1] ?? "", inner: m?.[2] ?? "" };
}

const scenario: Scenario = {
  ref: "x-spill",
  title: "Dynamic array tràn ô",
  async run(h: Harness) {
    const p = await projectWith(h, "Spill QA", [["grid-xlsx", XLSX]]);
    const abs = p.abs(XLSX);

    const typed = await h.step(
      "sp-1",
      "Gõ =SEQUENCE(3): 3 ô hiện 1, 2, 3",
      "Mở file Grid.xlsx, chọn ô E2, gõ =SEQUENCE(3) và nhấn Enter: các ô E2, E3, E4 lần lượt hiện 1, 2, 3 (công thức tràn xuống), ô E5 vẫn trống.",
      async (s) => {
        await openFromTree(XLSX);
        await testId("canvas-sheet-viewer", document, 20_000);
        await waitFor(() => version(), "the sheet layout", 20_000);
        await typeInto(ANCHOR_ROW, COL_E, "=SEQUENCE(3)");
        await shows(ANCHOR_ROW + 2, COL_E, "3");
        const got = column();
        s.check(got.join(",") === "1,2,3", `E2:E4 show ${JSON.stringify(got)}`);
        s.check(shown(ANCHOR_ROW + 3, COL_E) === null || shown(ANCHOR_ROW + 3, COL_E) === "", "E5 stays empty");
        await s.shot();
      },
    );
    if (!typed) {
      for (const [id, short] of [
        ["sp-2", "Gõ vào ô thứ hai: #SPILL!"],
        ["sp-3", "Xóa ô đó: dữ liệu tràn lại"],
        ["sp-4", "File lưu dạng dynamic array của Excel"],
        ["sp-5", "Cắt cả vùng tràn, dán chỗ khác: công thức đi theo"],
      ]) {
        h.skip(id, short, "", "skipped: sp-1 failed");
      }
      return;
    }

    await h.step(
      "sp-2",
      "Gõ vào ô thứ hai: #SPILL!",
      "Chọn ô E3 (ô thứ hai của vùng tràn), gõ 7 và nhấn Enter: ô E2 hiện #SPILL! vì vùng tràn bị chặn, E3 giữ số 7 và E4 trống (không còn giá trị tràn).",
      async (s) => {
        await typeInto(ANCHOR_ROW + 1, COL_E, "7");
        await shows(ANCHOR_ROW, COL_E, "#SPILL!");
        const got = column();
        s.check(got[0] === "#SPILL!", `E2 shows "${got[0]}"`);
        s.check(got[1] === "7", `E3 keeps the typed 7: "${got[1]}"`);
        s.check(!got[2], `E4 is empty again: "${got[2]}"`);
        const d = await cellXml(abs, "E2");
        s.check(/t="e"/.test(d.attrs) && d.inner.includes("<v>#SPILL!</v>"), `the file stores the error: ${d.attrs} ${d.inner}`);
        await s.shot();
      },
    );

    await h.step(
      "sp-3",
      "Xóa ô đó: dữ liệu tràn lại",
      "Chọn ô E3 và nhấn Delete: ô E2 hết báo lỗi và hiện lại 1, E3 hiện 2, E4 hiện 3 (vùng tràn trở lại).",
      async (s) => {
        await clearCell(ANCHOR_ROW + 1, COL_E);
        await shows(ANCHOR_ROW + 2, COL_E, "3");
        const got = column();
        s.check(got.join(",") === "1,2,3", `E2:E4 show ${JSON.stringify(got)} after the blocker is gone`);
        await s.shot();
      },
    );

    await h.step(
      "sp-4",
      "File lưu dạng dynamic array của Excel",
      "Trong file đã lưu, E2 là công thức mảng động: <f t=\"array\" ref=\"E2:E4\"> với _xlfn.SEQUENCE(3) và thuộc tính cm trỏ vào xl/metadata.xml (loại XLDAPR); E3 và E4 là ô giá trị thường (2 và 3) không có công thức. Thanh công thức ở E2 hiện =SEQUENCE(3), không có tiền tố _xlfn.",
      async (s) => {
        const a = await cellXml(abs, "E2");
        const f = a.inner.match(/<f([^>]*)>([^<]*)<\/f>/);
        s.check(!!f && /t="array"/.test(f[1]) && /ref="E2:E4"/.test(f[1]), `the anchor formula: ${f?.[0]}`);
        s.check(f?.[2] === "_xlfn.SEQUENCE(3)", `the file stores: ${f?.[2]}`);
        s.check(/cm="\d+"/.test(a.attrs), `the anchor has cm: ${a.attrs}`);
        s.check(/<v>1<\/v>/.test(a.inner), `the anchor caches 1: ${a.inner}`);
        for (const [ref, want] of [["E3", "2"], ["E4", "3"]]) {
          const c = await cellXml(abs, ref);
          s.check(c.inner === `<v>${want}</v>`, `${ref} is a plain cached value: ${c.inner}`);
        }
        const meta = (await zipPart(abs, "xl/metadata.xml")) ?? "";
        s.check(meta.includes('name="XLDAPR"') && meta.includes('fDynamic="1"'), "xl/metadata.xml declares the XLDAPR dynamic-array type");
        await clickCell(ANCHOR_ROW, COL_E);
        const input = await testId("formula-input", document, 5000);
        const bar = await waitFor(() => {
          const v = (input as HTMLInputElement | HTMLTextAreaElement).value;
          return v.length > 0 ? v : null;
        }, "the formula bar to show E2", 5000).catch(() => "");
        s.check(bar === "=SEQUENCE(3)", `the formula bar shows: ${bar}`);
        await s.shot();
      },
    );

    await h.step(
      "sp-5",
      "Cắt cả vùng tràn, dán chỗ khác: công thức đi theo",
      "Chọn E2:E4 (cả vùng tràn), ⌘X, chọn G2 và ⌘V: G2:G4 hiện 1, 2, 3 và E2:E4 trống. Trong file, G2 giữ công thức mảng động với vùng G2:G4, G3 và G4 là giá trị tràn, không có #SPILL!. ⌘Z trả file về đúng như trước.",
      async (s) => {
        const before = await fileBytes(abs);
        await dragCells(ANCHOR_ROW, COL_E, ANCHOR_ROW + 2, COL_E);
        await gridKey("x", { meta: true });
        await waitFor(() => byTestId("canvas-cut-ants", viewerRoot() as HTMLElement), "the frame of the cut", 3000);
        await clickCell(ANCHOR_ROW, COL_G);
        let prev = version();
        pasteText("1\n2\n3");
        await settle(prev, "the paste of the cut");
        await shows(ANCHOR_ROW + 2, COL_G, "3");
        s.check(column(COL_G).join(",") === "1,2,3", `G2:G4 show ${JSON.stringify(column(COL_G))}`);
        s.check(column().every((v) => !v), `E2:E4 are empty: ${JSON.stringify(column())}`);
        const a = await cellXml(abs, "G2");
        const f = a.inner.match(/<f([^>]*)>([^<]*)<\/f>/);
        s.check(!!f && /t="array"/.test(f[1]) && /ref="G2:G4"/.test(f[1]) && f[2] === "_xlfn.SEQUENCE(3)", `the anchor formula: ${f?.[0]}`);
        s.check(/cm="\d+"/.test(a.attrs) && /<v>1<\/v>/.test(a.inner), `the anchor has cm and caches 1: ${a.attrs} ${a.inner}`);
        for (const [ref, want] of [["G3", "2"], ["G4", "3"]]) {
          const c = await cellXml(abs, ref);
          s.check(c.inner === `<v>${want}</v>`, `${ref} is a plain cached value: ${c.inner}`);
        }
        for (const ref of ["E2", "E3", "E4"]) {
          const c = await cellXml(abs, ref);
          s.check(!/<[fv][ >]/.test(c.inner), `${ref} holds nothing: ${c.inner}`);
        }
        const sheet = (await zipPart(abs, "xl/worksheets/sheet1.xml")) ?? "";
        s.check(sheet.includes("<sheetData") && !sheet.includes("#SPILL!"), "no #SPILL! in the file");
        await s.shot();
        prev = version();
        await gridKey("z", { meta: true });
        await settle(prev, "the undo");
        await sleep(100);
        s.check(sameBytes(await fileBytes(abs), before), "⌘Z gives the file back byte for byte");
      },
    );
  },
};

export default scenario;
