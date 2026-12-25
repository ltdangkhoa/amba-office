/**
 * "XLOOKUP trong bảng tính": the engine computes `XLOOKUP` itself (it used to be an
 * unsupported function, shown as #AMBA?). Against the real app on the synthetic `grid-xlsx`
 * (sheet "Grid", 20 rows × 3 columns A-C, each cell holds `R<row><col>`): the formula is typed
 * through the cell editor, the shown value is read from the grid's own cells, and the value on
 * disk from the cached `<v>` of the saved file.
 */
import { byTestId, press, sleep, testId, waitFor } from "../dom";
import { openFromTree, projectWith, zipPart } from "../files";
import { a1, clickCell, grid, settle, version } from "../grid";
import type { Harness } from "../harness";
import type { Scenario } from "../scenario";

const XLSX = "desk/Grid.xlsx";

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

/** The text the grid shows in a cell. */
const shown = (row: number, col: number): string | null => grid().cellAt?.(row, col)?.cell.text ?? null;

/** Waits until the grid shows `want` in the cell; the last text shown. */
async function shows(row: number, col: number, want: string): Promise<string | null> {
  await waitFor(() => shown(row, col) === want, `${a1(row, col)} to show "${want}"`, 8000).catch(() => {});
  return shown(row, col);
}

/** The formula and cached value of a cell in the saved file. */
async function onDisk(abs: string, ref: string): Promise<{ f: string | null; v: string | null }> {
  const xml = (await zipPart(abs, "xl/worksheets/sheet1.xml")) ?? "";
  const cell = xml.match(new RegExp(`<c r="${ref}"[^>]*>([\\s\\S]*?)</c>`))?.[1] ?? "";
  const f = cell.match(/<f>([^<]*)<\/f>/)?.[1] ?? null;
  const v = cell.match(/<v>([^<]*)<\/v>/)?.[1] ?? null;
  return { f, v };
}

const scenario: Scenario = {
  ref: "x-xlookup",
  title: "XLOOKUP trong bảng tính",
  async run(h: Harness) {
    const p = await projectWith(h, "XLOOKUP QA", [["grid-xlsx", XLSX]]);
    const abs = p.abs(XLSX);

    const typed = await h.step("xl-1", "Gõ =XLOOKUP rồi Enter: hiện kết quả", "Mở file Grid.xlsx, chọn ô E2, gõ =XLOOKUP(\"R3A\",A1:A20,B1:B20) và nhấn Enter: ô E2 hiện R3B (ô cột B cùng hàng với R3A), không phải #AMBA?, và file lưu công thức XLOOKUP cùng giá trị R3B.", async (s) => {
      await openFromTree(XLSX);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 20_000);
      await typeInto(1, 4, '=XLOOKUP("R3A",A1:A20,B1:B20)');
      const text = await shows(1, 4, "R3B");
      s.check(text === "R3B", `E2 shows "${text}"`);
      const d = await onDisk(abs, "E2");
      s.check(!!d.f && /XLOOKUP\("R3A",A1:A20,B1:B20\)/.test(d.f.replace(/&quot;/g, '"')), `the file keeps the formula: ${d.f}`);
      s.check(d.v === "R3B", `the file's cached value is "${d.v}"`);
      await s.shot();
    });
    if (!typed) {
      for (const [id, short] of [["xl-2", "Sửa ô nguồn: XLOOKUP cập nhật"], ["xl-3", "if_not_found: hiện chữ dự phòng"], ["xl-4", "File lưu _xlfn., thanh công thức không hiện"]]) h.skip(id, short, "", "skipped: xl-1 failed");
      return;
    }

    await h.step("xl-2", "Sửa ô nguồn: XLOOKUP cập nhật", "Chọn ô B3 (ô nguồn mà E2 tra ra), gõ 250 và nhấn Enter: ô E2 tự cập nhật thành 250, và file lưu giá trị 250 cho E2.", async (s) => {
      await typeInto(2, 1, "250");
      const text = await shows(1, 4, "250");
      s.check(text === "250", `E2 shows "${text}" after B3 changed`);
      const d = await onDisk(abs, "E2");
      s.check(d.v === "250", `the file's cached value of E2 is "${d.v}"`);
      await s.shot();
    });

    await h.step("xl-3", "if_not_found: hiện chữ dự phòng", "Chọn ô E3, gõ =XLOOKUP(\"R99A\",A1:A20,B1:B20,\"Không tìm thấy\") và nhấn Enter: mã R99A không có trong cột A nên ô E3 hiện \"Không tìm thấy\" thay cho #N/A, và file lưu đúng chữ đó.", async (s) => {
      await typeInto(2, 4, '=XLOOKUP("R99A",A1:A20,B1:B20,"Không tìm thấy")');
      const text = await shows(2, 4, "Không tìm thấy");
      s.check(text === "Không tìm thấy", `E3 shows "${text}"`);
      const d = await onDisk(abs, "E3");
      s.check(d.v === "Không tìm thấy", `the file's cached value of E3 is "${d.v}"`);
      await s.shot();
    });

    await h.step("xl-4", "File lưu _xlfn., thanh công thức không hiện", "Chọn ô E2: thanh công thức hiện =XLOOKUP(\"R3A\",A1:A20,B1:B20), không có tiền tố _xlfn.; còn trong file, công thức được lưu là _xlfn.XLOOKUP(…) để Excel mở ra tính đúng thay vì báo #NAME?.", async (s) => {
      const d = await onDisk(abs, "E2");
      s.check(!!d.f && d.f.startsWith("_xlfn.XLOOKUP("), `the file stores: ${d.f}`);
      s.check(!!d.f && !d.f.includes("_xlfn._xlfn."), "the prefix is not doubled");
      await clickCell(1, 4);
      const input = await testId("formula-input", document, 5000);
      const bar = await waitFor(() => {
        const v = (input as HTMLInputElement | HTMLTextAreaElement).value;
        return v.length > 0 ? v : null;
      }, "the formula bar to show E2", 5000).catch(() => "");
      s.check(bar === '=XLOOKUP("R3A",A1:A20,B1:B20)', `the formula bar shows: ${bar}`);
      s.check(!/_xlfn/i.test(bar), "no _xlfn. in the formula bar");
      await s.shot();
    });
  },
};

export default scenario;
