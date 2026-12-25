/**
 * "TRUE/FALSE là kiểu giá trị thật": a typed TRUE is a logical cell (`t="b"`), a
 * comparison shows FALSE and is saved `t="b"`, SUM skips logicals of a range while COUNTA
 * counts them and `SUM(TRUE,…)` counts a typed one, sorting puts logicals after texts, and
 * ⌘Z restores the order. Against the real app on the synthetic `spill2-xlsx` (sheet "Grid",
 * text in A1:C20): values go into E1:E5 and formulas into G1:G4 through the cell editor; the
 * values are read from the grid's own cells and the saved file's XML.
 */
import { byTestId, click, frames, press, sleep, testId, waitFor } from "../dom";
import { officeVerify, openFromTree, projectWith, zipPart } from "../files";
import { a1, cellPoint, clickCell, grid, gridKey, settle, version } from "../grid";
import type { Harness, StepContext } from "../harness";
import { menuItem } from "../cellMenu";
import type { Scenario } from "../scenario";

const XLSX = "desk/Bool.xlsx";
const COL_E = 4;
const COL_G = 6;
const TYPED = ["TRUE", "3", "b", "FALSE", "1"];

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

/** Right-clicks cell (row, col) and runs the host menu's item `id`. */
async function menuOn(row: number, col: number, id: string) {
  await clickCell(row, col);
  const p = cellPoint(row, col);
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 2, buttons: 2 }));
  const item = await menuItem(id);
  if (item.hasAttribute("disabled")) throw new Error(`the menu item ${id} is disabled`);
  click(item);
  await frames(2);
}

const scenario: Scenario = {
  ref: "x-bool",
  title: "TRUE/FALSE là kiểu giá trị: gõ TRUE, phép so sánh, SUM bỏ qua, sắp xếp, ⌘Z",
  async run(h: Harness) {
    const p = await projectWith(h, "Bool QA", [["spill2-xlsx", XLSX]]);
    const abs = p.abs(XLSX);

    const typed = await h.step(
      "xb-1",
      "Gõ TRUE/FALSE thành ô logic",
      "Mở Bool.xlsx, gõ TRUE, 3, b, FALSE, 1 vào E1:E5: lưới hiện TRUE và FALSE, file lưu E1 và E4 là ô logic (t=\"b\").",
      async (s) => {
        await openFromTree(XLSX);
        await testId("canvas-sheet-viewer", document, 20_000);
        await waitFor(() => version(), "the sheet layout", 20_000);
        for (const [i, v] of TYPED.entries()) await typeInto(i, COL_E, v);
        const e = await columnShows(COL_E, TYPED);
        s.check(e.join(",") === TYPED.join(","), `E1:E5 show ${JSON.stringify(e)}`);
        const e1 = await cellXml(abs, "E1");
        const e4 = await cellXml(abs, "E4");
        s.check(/t="b"/.test(e1.attrs) && e1.inner === "<v>1</v>", `E1 is saved as TRUE: ${e1.attrs} ${e1.inner}`);
        s.check(/t="b"/.test(e4.attrs) && e4.inner === "<v>0</v>", `E4 is saved as FALSE: ${e4.attrs} ${e4.inner}`);
        await s.shot();
      },
    );
    if (!typed) {
      for (const id of ["xb-2", "xb-3", "xb-4"]) h.skip(id, id, "", "skipped: xb-1 failed");
      return;
    }

    await h.step(
      "xb-2",
      "So sánh hiện FALSE; SUM bỏ qua TRUE/FALSE, COUNTA đếm",
      "G1 gõ =E5>2 hiện FALSE và file lưu t=\"b\"; G2 =SUM(E1:E5) hiện 4; G3 =COUNTA(E1:E5) hiện 5; G4 =SUM(TRUE,E2) hiện 4.",
      async (s) => {
        await typeInto(0, COL_G, "=E5>2");
        await typeInto(1, COL_G, "=SUM(E1:E5)");
        await typeInto(2, COL_G, "=COUNTA(E1:E5)");
        await typeInto(3, COL_G, "=SUM(TRUE,E2)");
        const g = await columnShows(COL_G, ["FALSE", "4", "5", "4"]);
        s.check(g.join(",") === "FALSE,4,5,4", `G1:G4 show ${JSON.stringify(g)}`);
        const g1 = await cellXml(abs, "G1");
        s.check(/t="b"/.test(g1.attrs) && g1.inner.endsWith("<v>0</v>"), `G1 caches FALSE as a logical: ${g1.attrs} ${g1.inner}`);
        await verified(s, abs, "after the formulas");
        await s.shot();
      },
    );

    await h.step(
      "xb-3",
      "Sắp xếp: số, chữ, rồi FALSE, TRUE",
      "Chuột phải vào E1, chọn \"Sắp xếp A → Z\": E1:E5 hiện 1, 3, b, FALSE, TRUE (như Excel); G2 vẫn là 4.",
      async (s) => {
        const prev = version();
        await menuOn(0, COL_E, "sort-asc");
        await settle(prev, "the sort");
        const e = await columnShows(COL_E, ["1", "3", "b", "FALSE", "TRUE"]);
        s.check(e.join(",") === "1,3,b,FALSE,TRUE", `E1:E5 show ${JSON.stringify(e)}`);
        s.check((await shows(1, COL_G, "4")) === "4", `G2 shows "${shown(1, COL_G)}"`);
        await verified(s, abs, "after the sort");
        await s.shot();
      },
    );

    await h.step(
      "xb-4",
      "⌘Z trả lại thứ tự cũ",
      "Bấm ⌘Z: E1:E5 lại là TRUE, 3, b, FALSE, 1; E1 vẫn là ô logic trong file; G1 vẫn hiện FALSE.",
      async (s) => {
        const prev = version();
        await gridKey("z", { meta: true });
        await settle(prev, "the undo");
        const e = await columnShows(COL_E, TYPED);
        s.check(e.join(",") === TYPED.join(","), `after ⌘Z E1:E5 show ${JSON.stringify(e)}`);
        const e1 = await cellXml(abs, "E1");
        s.check(/t="b"/.test(e1.attrs), `E1 is still a logical: ${e1.attrs} ${e1.inner}`);
        s.check((await shows(0, COL_G, "FALSE")) === "FALSE", `G1 shows "${shown(0, COL_G)}"`);
        await verified(s, abs, "after the undo");
      },
    );
  },
};

export default scenario;
