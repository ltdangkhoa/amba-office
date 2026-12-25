/**
 * Whole-column, whole-row and whole-sheet formats as column and row styles, and
 * Delete on the whole sheet clearing it, against the real app on the synthetic `parity8-xlsx`
 * (`Fmt`: values in A1:D20, B1 italic; `Data`: the table `ClearTbl` on A1:C11, a picture and a
 * chart, column D 20 wide; `Refs`: A1 `=Data!A2`) and `xls-structure` for the binary save.
 *
 * - a header click formats the whole column / row (the format bar sends the full extent), stored as
 *   a `<col style>` / `<row s customFormat>`, so an empty cell far below reads the format;
 * - the corner formats the sheet; the painter fills whole columns from one cell;
 * - on the corner the Insert entries are greyed out and ⌘⇧= writes nothing;
 * - corner + ⌘- clears the sheet in one write (cells, table, picture, chart, widths), a ref from
 *   another sheet turns #REF!, ⌘Z brings everything back;
 * - an .xls saves a whole-column and a whole-row format (COLINFO / ROW `ixfe`), read back from disk.
 *
 * Every step undoes its own writes and compares the file's bytes with how the step found them.
 */
import { SHEET_COLS, SHEET_ROWS } from "amba-office-render";
import { byTestId, click, frames, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes, zipNames, zipPart } from "../files";
import { cellPoint, clickCell, clickColumnHeader, clickRowHeader, control, displayed, engineFormat, fullSelection, grid, gridKey, pickControl, pressControl, sameRect, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { isCompoundFile } from "../xls";
import { host } from "../host";
import type { Scenario } from "../scenario";

const FILE = "desk/Parity8.xlsx";
const XLS = "desk/Structure.xls";
const R = SHEET_ROWS - 1;
const C = SHEET_COLS - 1;
const SHEET_ALL = { firstRow: 0, firstCol: 0, lastRow: R, lastCol: C };

const root = () => viewerRoot() as HTMLElement;
const notice = () => byTestId("canvas-notice", root())?.textContent?.trim() ?? "";
/** A binary refusal names the format (".xls", ".xlsx"); an "Undone" notice left from ⌘Z does not. */
const refused = () => /\.xls/i.test(notice());
/** The open cell menu: an app's own, or the one of the packages. */
const menu = () => document.querySelector<HTMLElement>('.document-context-menu, [data-testid="context-menu"]');
const tabOf = (name: string) => Array.from(viewerRoot().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]')).find((t) => t.dataset.sheet === name || t.textContent?.trim() === name) ?? null;
const show = (r: { firstRow: number; firstCol: number; lastRow: number; lastCol: number }) => `${r.firstRow},${r.firstCol}→${r.lastRow},${r.lastCol}`;

/** The files' absolute paths, set when the scenario starts. */
const ABS = { xlsx: "", xls: "" };

async function toTop() {
  grid().scrollTo?.(0, 0);
  await sleep(200);
}

async function toSheet(sheet: string) {
  const tab = await waitFor(() => tabOf(sheet), `the ${sheet} tab`, 20_000);
  if (grid().sheet?.() !== sheet) click(tab);
  await waitFor(() => grid().sheet?.() === sheet || null, `the ${sheet} sheet`, 20_000);
  await frames(4);
  await sleep(300);
}

/** Clicks the corner above row 1 (selects the sheet). */
async function clickCorner() {
  const g = grid();
  const r = g.el.getBoundingClientRect();
  const z = g.zoom?.value ?? 1;
  const geo = g.geometry.value!;
  const x = r.left + g.el.clientLeft + (geo.headerW / 2) * z;
  const y = r.top + g.el.clientTop + (geo.headerH / 2) * z;
  for (const type of ["pointerdown", "mousedown", "pointerup", "mouseup", "click"]) {
    const Ev = type.startsWith("pointer") ? PointerEvent : MouseEvent;
    g.el.dispatchEvent(new Ev(type, { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") ? 1 : 0 }));
  }
  await frames(2);
}

/** Runs `act` and waits for its write to land. */
async function write(what: string, act: () => Promise<unknown> | unknown) {
  const prev = version();
  await act();
  await settle(prev, what);
}

async function undoTo(s: StepContext, abs: string, before: Uint8Array, times = 1) {
  for (let i = 0; i < times; i++) {
    const prev = version();
    await gridKey("z", { meta: true });
    await settle(prev, "⌘Z");
  }
  await sleep(300);
  s.check(sameBytes(await fileBytes(abs), before), "⌘Z gives back the file byte for byte");
}

/** The XML of the worksheet part holding the sheet named `name`. */
async function sheetXml(abs: string, name: string): Promise<string> {
  const wb = (await zipPart(abs, "xl/workbook.xml")) ?? "";
  const rels = (await zipPart(abs, "xl/_rels/workbook.xml.rels")) ?? "";
  const rid = new RegExp(`<sheet [^>]*name="${name}"[^>]*r:id="([^"]+)"`).exec(wb)?.[1] ?? "";
  const target = new RegExp(`Id="${rid}"[^>]*Target="([^"]+)"|Target="([^"]+)"[^>]*Id="${rid}"`).exec(rels);
  const t = (target?.[1] ?? target?.[2] ?? "").replace(/^\/?xl\//, "");
  return (await zipPart(abs, `xl/${t}`)) ?? "";
}

/** Pictures and charts the host draws on `sheet`. */
async function drawingsOn(f: SheetFile, sheet: string): Promise<number> {
  const r = await host().charts({ ...f, sheet }, "en");
  return r?.charts?.length ?? 0;
}

/** Right-clicks at (x, y), opens the Insert submenu and reads its entries with their disabled state. */
async function insertEntriesAt(x: number, y: number): Promise<Array<{ id: string; disabled: boolean }>> {
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 2, buttons: 2 }));
  await waitFor(() => menu(), "the cell menu", 5000);
  await frames(3);
  const out: Array<{ id: string; disabled: boolean }> = [];
  const row = menu()?.querySelector<HTMLElement>('[data-item-id="insert-menu"]');
  if (row) {
    if (row.getAttribute("aria-expanded") !== "true") click(row);
    await waitFor(() => document.querySelector("[data-ctx-submenu]"), "the Insert submenu", 3000).catch(() => null);
    await frames(3);
    for (const e of document.querySelectorAll<HTMLButtonElement>("[data-ctx-submenu] [data-item-id]")) out.push({ id: e.dataset.itemId ?? "", disabled: e.disabled || e.getAttribute("aria-disabled") === "true" });
  }
  for (let i = 0; i < 3 && menu(); i++) {
    press("Escape", {}, document.activeElement ?? document.body);
    await frames(2);
  }
  await waitFor(() => !menu() || null, "the menu to close", 3000).catch(() => null);
  await frames(2);
  return out;
}

const scenario: Scenario = {
  ref: "x-parity-axis",
  title: "Whole-column, whole-row and whole-sheet formats as column and row styles; Delete on the whole sheet clears it, inserts greyed out",
  async run(h: Harness) {
    const p = await projectWith(h, "Parity 8 QA", [
      ["parity8-xlsx", FILE],
      ["xls-structure", XLS],
    ]);
    ABS.xlsx = p.abs(FILE);
    ABS.xls = p.abs(XLS);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: "Fmt" };

    const opened = await h.step("p8-col-format", "Định dạng cả cột: kiểu cột", "Bấm tiêu đề cột C, ⌘B: cả cột C in đậm, kể cả ô trống C5000 và C9000 (lưu thành kiểu cột <col style>), cột D không đổi. ⌘Z trả file về đúng từng byte.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => (grid().sheet?.() === "Fmt" ? version() : null), "the sheet layout", 20_000);
      const before = await fileBytes(ABS.xlsx);
      await toTop();
      await clickColumnHeader(2);
      s.must(sameRect(fullSelection(), { firstRow: 0, firstCol: 2, lastRow: R, lastCol: 2 }), `column C to the sheet's end (${show(fullSelection())})`);
      await write("bold column C", () => gridKey("b", { meta: true }));
      const xml = await sheetXml(ABS.xlsx, "Fmt");
      s.check(/<col [^>]*min="3"[^>]*style="\d+"/.test(xml), `a column style on C: ${/<cols>.*?<\/cols>/s.exec(xml)?.[0] ?? "(no <cols>)"}`);
      s.check((await engineFormat(f, 4999, 2)).bold, "empty C5000 reads bold");
      s.check((await engineFormat(f, 8999, 2)).bold, "empty C9000 reads bold");
      s.check((await engineFormat(f, 4, 2)).bold, "C5 (a value) is bold");
      s.check(!(await engineFormat(f, 4999, 3)).bold, "D5000 is not bold");
      await s.shot("col-bold");
      await undoTo(s, ABS.xlsx, before);
    });
    if (!opened) {
      for (const id of ["p8-row-fill", "p8-sheet-font", "p8-painter-col", "p8-sheet-insert-grey", "p8-sheet-delete", "p8-xls-col-format"]) h.skip(id, id, "", "skipped: step p8-col-format failed");
      return;
    }

    await h.step("p8-row-fill", "Tô nền cả hàng", "Tô đỏ cả cột D (bấm tiêu đề), rồi bấm tiêu đề hàng 4 và tô vàng: cả hàng 4 tới cột XFD vàng; D4 vàng (tô sau thắng), D7 vẫn đỏ. ⌘Z hai lần trả file về.", async (s) => {
      const before = await fileBytes(ABS.xlsx);
      await toTop();
      await clickColumnHeader(3);
      await write("red column D", () => pickControl("fill", "FF0000", true));
      await clickRowHeader(3);
      s.must(sameRect(fullSelection(), { firstRow: 3, firstCol: 0, lastRow: 3, lastCol: C }), `row 4 to the sheet's end (${show(fullSelection())})`);
      await write("yellow row 4", () => pickControl("fill", "FFFF00", true));
      s.check((await engineFormat(f, 3, 16_000)).fill === "FFFF00", `far right of row 4 is yellow (${(await engineFormat(f, 3, 16_000)).fill})`);
      s.check((await engineFormat(f, 3, 3)).fill === "FFFF00", `D4 is yellow (${(await engineFormat(f, 3, 3)).fill})`);
      s.check((await engineFormat(f, 6, 3)).fill === "FF0000", `D7 stays red (${(await engineFormat(f, 6, 3)).fill})`);
      s.check((await engineFormat(f, 49_999, 3)).fill === "FF0000", `empty D50000 is red (${(await engineFormat(f, 49_999, 3)).fill})`);
      await s.shot("row-fill");
      await undoTo(s, ABS.xlsx, before, 2);
    });

    await h.step("p8-sheet-font", "Cỡ chữ cả trang", "Bấm ô góc, chọn cỡ chữ 14: ô trống xa (XFA900000) đọc cỡ 14; ghi xong ngay. ⌘Z trả file về.", async (s) => {
      const before = await fileBytes(ABS.xlsx);
      await toTop();
      await clickCell(2, 2);
      await clickCorner();
      s.must(sameRect(fullSelection(), SHEET_ALL), `the corner selects the sheet (${show(fullSelection())})`);
      const t0 = performance.now();
      // The size box: type 14 and confirm, as a person does.
      await write("size 14 on the sheet", async () => {
        const box = (await control("size")) as HTMLInputElement;
        box.focus();
        box.value = "14";
        box.dispatchEvent(new Event("input", { bubbles: true }));
        box.dispatchEvent(new Event("change", { bubbles: true }));
      });
      const ms = Math.round(performance.now() - t0);
      s.check((await engineFormat(f, 899_999, 16_380)).fontSize === 14, `XFA900000 reads size ${(await engineFormat(f, 899_999, 16_380)).fontSize}`);
      s.check((await engineFormat(f, 5, 1)).fontSize === 14, `B6 reads size ${(await engineFormat(f, 5, 1)).fontSize}`);
      s.check(ms < 5000, `written in ${ms} ms`);
      await undoTo(s, ABS.xlsx, before);
    });

    await h.step("p8-painter-col", "Chổi định dạng lên cả cột", "Chọn B1 (nghiêng), bấm chổi định dạng, bấm tiêu đề cột F: cả cột F nghiêng, kể cả ô trống F70000. ⌘Z trả file về.", async (s) => {
      const before = await fileBytes(ABS.xlsx);
      await toTop();
      await clickCell(0, 1);
      s.must((await engineFormat(f, 0, 1)).italic, "B1 is italic");
      await pressControl("painter");
      await write("paint column F", () => clickColumnHeader(5));
      s.check((await engineFormat(f, 69_999, 5)).italic, "empty F70000 reads italic");
      s.check((await engineFormat(f, 4, 5)).italic, "F5 reads italic");
      await undoTo(s, ABS.xlsx, before);
    });

    await h.step("p8-sheet-insert-grey", "Chọn cả trang: mục Chèn bị làm mờ", "Bấm ô góc, chuột phải: các mục Chèn bị làm mờ; ⌘⇧= không làm gì, file không đổi.", async (s) => {
      const before = await fileBytes(ABS.xlsx);
      await toTop();
      await clickCorner();
      s.must(sameRect(fullSelection(), SHEET_ALL), `the corner selects the sheet (${show(fullSelection())})`);
      const at = cellPoint(4, 2);
      const entries = await insertEntriesAt(at.x, at.y);
      s.check(entries.length > 0, `the Insert submenu has ${entries.map((e) => e.id).join(", ")}`);
      s.check(entries.every((e) => e.disabled), `every Insert entry is greyed out (${entries.map((e) => `${e.id}${e.disabled ? " off" : " on"}`).join(", ")})`);
      await s.shot("insert-grey");
      s.check(sameRect(fullSelection(), SHEET_ALL), "the sheet stays selected");
      const prev = version();
      await gridKey("=", { meta: true, shift: true });
      await sleep(1200);
      s.check(version() === prev, "⌘⇧= wrote nothing");
      s.check(!byTestId("canvas-structure-dialog", viewerRoot()), "no dialog opened");
      s.check(sameBytes(await fileBytes(ABS.xlsx), before), "the file is unchanged");
    });

    await h.step("p8-sheet-delete", "Ô góc + ⌘-: xóa sạch trang", "Trang Data có bảng, ảnh và biểu đồ. Bấm ô góc, ⌘-: trang trống (không ô, bảng, ảnh, biểu đồ, độ rộng cột), Refs!A1 = Data!A2 thành #REF!. ⌘Z đưa tất cả trở lại.", async (s) => {
      await toSheet("Data");
      const d: SheetFile = { ...f, sheet: "Data" };
      const before = await fileBytes(ABS.xlsx);
      s.must((await displayed(d, 0, 0, 2, 3)).get("A1")?.text === "Tên", "Data!A1 is the table's header");
      const drawn = await drawingsOn(d, "Data");
      s.must(drawn >= 2, `the picture and the chart are drawn (${drawn})`);
      await toTop();
      await clickCorner();
      s.must(sameRect(fullSelection(), SHEET_ALL), `the corner selects the sheet (${show(fullSelection())})`);
      const t0 = performance.now();
      await write("clear Data", () => gridKey("-", { meta: true }));
      const ms = Math.round(performance.now() - t0);
      s.check(!byTestId("canvas-structure-dialog", viewerRoot()), "no dialog");
      s.check(host().texts("canvas_sheet_cleared").includes(notice()), `the notice reads "${notice()}"`);
      const cells = await displayed(d, 0, 0, 20, 6);
      s.check([...cells.values()].every((c) => !c.text), `no cell shows text (${[...cells.values()].filter((c) => c.text).map((c) => c.text).join(", ")})`);
      const xml = await sheetXml(ABS.xlsx, "Data");
      s.check(!/<c /.test(xml), "the sheet has no <c>");
      s.check(!/<cols>/.test(xml), "no column widths remain");
      s.check(!/<tablePart/.test(xml) && !(await zipNames(ABS.xlsx)).some((n) => /^xl\/tables\//.test(n)), "the table is gone");
      s.check((await drawingsOn(d, "Data")) === 0, "no picture or chart is drawn");
      await waitFor(() => (grid().geometry.value?.lastRow ?? 0) <= 0 || null, "the grid to reload the empty sheet", 5000).catch(() => null);
      s.check((grid().geometry.value?.lastRow ?? 0) <= 0, `the grid shows an empty sheet (last row ${grid().geometry.value?.lastRow})`);
      s.check(sameRect(fullSelection(), SHEET_ALL), "the sheet stays selected");
      s.note(`cleared in ${ms} ms`);
      const ref = (await displayed({ ...f, sheet: "Refs" }, 0, 0, 1, 1)).get("A1");
      s.check((ref?.formula ?? "").includes("#REF!"), `Refs!A1 is ${ref?.formula}`);
      await s.shot("cleared");
      await undoTo(s, ABS.xlsx, before);
      s.check((await displayed(d, 0, 0, 2, 3)).get("A1")?.text === "Tên", "⌘Z brings the table back");
      await waitFor(async () => ((await drawingsOn(d, "Data")) >= 2 ? true : null), "the drawings to come back", 5000).catch(() => null);
      s.check((await drawingsOn(d, "Data")) >= 2, "⌘Z brings the picture and the chart back");
      await toSheet("Fmt");
    });

    await h.step("p8-xls-col-format", ".xls: định dạng cả cột và cả hàng", "Trong file .xls, bấm tiêu đề cột B, ⌘B: lưu ngay vào .xls, ô trống B500 đọc đậm khi đọc lại file; ⌘Z trả file về. Rồi bấm tiêu đề hàng 9, ⌘I: ô trống G9 đọc nghiêng; ⌘Z trả file về.", async (s) => {
      await openFromTree(XLS);
      await waitFor(() => (grid().el?.isConnected && /\.xls$/i.test(XLS) && grid().sheet?.() ? version() : null), "the .xls layout", 20_000);
      await sleep(500);
      const x: SheetFile = { projectId: f.projectId, path: XLS, sheet: grid().sheet?.() ?? "" };
      const before = await fileBytes(ABS.xls);
      await toTop();
      await clickColumnHeader(1);
      s.must(fullSelection().lastRow === R && fullSelection().firstCol === 1, `column B to the sheet's end (${show(fullSelection())})`);
      await write("bold column B", () => gridKey("b", { meta: true }));
      s.check(!refused(), `no refusal notice (${notice()})`);
      const saved = await fileBytes(ABS.xls);
      s.check(!sameBytes(saved, before), "the .xls was saved");
      s.check(isCompoundFile(saved), "the file on disk is still an .xls (compound file)");
      s.check((await engineFormat(x, 499, 1)).bold, "the saved .xls read again: empty B500 is bold");
      s.check(!(await engineFormat(x, 499, 3)).bold, "D500 is not bold");
      await s.shot("xls-col-bold");
      await undoTo(s, ABS.xls, before);

      await toTop();
      await clickRowHeader(8);
      s.must(fullSelection().firstRow === 8 && fullSelection().lastCol >= 255, `row 9 across the sheet (${show(fullSelection())})`);
      await write("italic row 9", () => gridKey("i", { meta: true }));
      s.check(!refused(), `no refusal notice (${notice()})`);
      s.check(!sameBytes(await fileBytes(ABS.xls), before), "the .xls was saved");
      s.check((await engineFormat(x, 8, 6)).italic, "the saved .xls read again: empty G9 is italic");
      s.check(!(await engineFormat(x, 9, 6)).italic, "G10 is not italic");
      await undoTo(s, ABS.xls, before);
    });
  },
};

export default scenario;
