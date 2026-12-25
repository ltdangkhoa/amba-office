/**
 * The chart tools of the grid, on the synthetic `chart-edit-xlsx` (sheet `Biểu đồ`: Tháng / Doanh
 * thu / Chi phí over A1:C6 and a column chart of Doanh thu titled "Doanh thu theo tháng" over E2,
 * 480 x 288 px) and the BIFF column chart `bin-xls-column-chart`.
 *
 * A click selects the chart: the format bar shows the chart's controls and a right-click opens the
 * chart menu. The chart is moved and resized with the pointer, then each chart edit (title, type,
 * series range, legend, axis title) is made through the menu or the bar and read back from the
 * chart part (`xl/charts/chart1.xml`) and the drawn chart. ⌘Z / ⇧⌘Z step one edit; closing and
 * reopening the file keeps every change; on .xls the tools are greyed out with the reason. The
 * prompts open on the chart's current title, axis title and series ranges, and the type and legend
 * menus tick the current choice, refreshed after each write.
 */
import { click, drag, frames, press, sleep, testId, waitFor } from "../dom";
import { closeFile, openFromTree, projectWith, zipPart } from "../files";
import { bar, clickCell, control, dragCells, grid, gridKey, pickControl, pressControl, version, viewerRoot } from "../grid";
import { isOff, menuAt, promptFields, setField, wrote } from "../tables";
import { answerDialog } from "../dialog";
import type { Harness } from "../harness";
import { host, type QaChart } from "../host";
import type { Scenario } from "../scenario";

const FILE = "desk/Bieu do sua.xlsx";
const XLS = "desk/Bieu do.xls";
const S = "Biểu đồ";
const PART = "xl/charts/chart1.xml";

const IDS: Array<[string, string]> = [
  ["x-chart-edit-2", "Kéo dời và kéo tay nắm đổi cỡ biểu đồ"],
  ["x-chart-edit-3", "Sửa tiêu đề biểu đồ từ menu chuột phải"],
  ["x-chart-edit-4", "Đổi loại biểu đồ sang đường từ thanh công cụ"],
  ["x-chart-edit-5", "Đổi vùng dữ liệu của chuỗi"],
  ["x-chart-edit-6", "Chú giải lên trên rồi ẩn đi"],
  ["x-chart-edit-7", "Đặt tiêu đề trục dọc"],
  ["x-chart-edit-8", "⌘Z / ⇧⌘Z từng bước một"],
  ["x-chart-edit-9", "Đóng và mở lại file: mọi thay đổi còn nguyên"],
  ["x-chart-edit-11", "Hộp nhập mở sẵn tiêu đề, tiêu đề trục và vùng dữ liệu hiện tại"],
  ["x-chart-edit-12", "Menu loại biểu đồ và chú giải đánh dấu lựa chọn hiện tại"],
];

const tabOf = (name: string) => Array.from(viewerRoot().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]')).find((t) => t.dataset.sheet === name || t.textContent?.trim() === name) ?? null;
/** The drawing the grid has selected (dev hook). */
const selected = () => (grid() as unknown as { drawing?: () => QaChart | null }).drawing?.() ?? null;
const chartSelected = () => selected()?.kind === "chart";

async function open(rel: string, sheet: string) {
  await openFromTree(rel);
  await waitFor(() => tabOf(sheet), `the ${sheet} tab`, 20_000);
  await waitFor(() => grid().sheet?.() === sheet || null, `the ${sheet} sheet`, 20_000);
  await waitFor(() => (version() ? true : null), "the sheet layout", 20_000);
  await frames(4);
  await sleep(500);
}

const closeMenu = () => press("Escape", {}, document.activeElement ?? document.body);
/** Whether a menu row shows its check mark (the current choice). */
const ticked = (item: HTMLElement) => item.dataset.checked === "true" || item.getAttribute("aria-checked") === "true";
/** Whether the bar's menu option `fb-<id>-<value>` shows its check mark. */
const barTicked = (id: string, value: string) => !!bar().querySelector(`[data-testid="fb-${id}-${value}"] .fb-check`);

const scenario: Scenario = {
  ref: "x-chart-edit",
  title: "Chart tools: select a chart, move and resize it, edit its title, type, series range, legend and axis title (menu and format bar); one ⌘Z each; kept after reopen; off on .xls",
  async run(h: Harness) {
    const p = await projectWith(h, "Chart edit QA", [
      ["chart-edit-xlsx", FILE],
      ["bin-xls-column-chart", XLS],
    ]);
    const abs = p.abs(FILE);
    const objects = async (path: string, sheet: string) => (await host().charts({ projectId: p.project.id, path, sheet }, "en")).charts;
    const chart = async () => (await objects(FILE, S)).find((o) => o.kind === "chart");
    const xml = async () => (await zipPart(abs, PART)) ?? "";
    /** A cell inside the chart, from its current anchor. */
    const inside = async (): Promise<[number, number]> => {
      const c = (await chart())!;
      return [c.from.row + 4, c.from.col + 2];
    };
    /** Right-clicks the chart and runs its menu entry `id` (opening submenus as the user would). */
    const chartMenu = async (id: string) => {
      const [r, c] = await inside();
      const item = await menuAt(r, c, id);
      if (isOff(item)) throw new Error(`${id} is disabled`);
      click(item);
      await frames(2);
    };
    /** Answers the open prompt with `value`. */
    const answer = async (what: string, value: string) => {
      const f = await promptFields(what);
      await setField(f.input, value);
      await answerDialog("confirm");
    };

    const first = await h.step(
      "x-chart-edit-1",
      "Bấm chọn biểu đồ: hiện công cụ biểu đồ",
      "Mở Bieu do sua.xlsx, bấm vào giữa biểu đồ: biểu đồ được chọn, thanh công cụ hiện các nút Tiêu đề biểu đồ, Tiêu đề trục, Chú giải, Đổi loại biểu đồ, Chọn dữ liệu. Chuột phải vào biểu đồ: menu biểu đồ có các mục đó (không phải menu ô).",
      async (s) => {
        await open(FILE, S);
        const c = await chart();
        s.must(!!c && c.native, `a native chart at E2 (${c?.from.col},${c?.from.row})`);
        s.check(c!.list.length > 0 && atob(c!.list).includes("Doanh thu theo th"), "the chart draws its title");
        const [r, col] = await inside();
        await clickCell(r, col);
        await waitFor(() => chartSelected() || null, "the chart is selected", 4000).catch(() => null);
        s.check(chartSelected(), `the chart is selected (${selected()?.kind ?? "nothing"})`);
        for (const id of ["chart-title", "chart-axis", "chart-legend", "chart-type", "chart-data"]) s.check(!!bar().querySelector(`[data-testid="fb-${id}"]`) || !!bar().querySelector('[data-testid="fb-more"]'), `the bar has ${id}`);
        await s.shot("chart-selected");
        const item = await menuAt(r, col, "chart-type-line");
        s.check(!isOff(item), "the chart menu offers Change chart type ▸ Line");
        s.check(!document.querySelector('[data-item-id="copy"]'), "the chart menu replaces the cell menu");
        await s.shot("chart-menu");
        closeMenu();
        await frames(2);
        await clickCell(0, 0);
        s.check(!chartSelected() && !bar().querySelector('[data-testid="fb-chart-type"]'), "a click on a cell drops the chart and its tools");
      },
    );
    if (!first) {
      for (const [id, short] of IDS) h.skip(id, short, "", "skipped: step x-chart-edit-1 failed");
      return;
    }

    await h.step("x-chart-edit-2", "Kéo dời và kéo tay nắm đổi cỡ biểu đồ", "Kéo biểu đồ xuống 2 dòng: neo từ E2 sang E4. Chọn lại, kéo tay nắm giữa cạnh dưới xuống 40 px: biểu đồ cao hơn, vẫn neo ở E4.", async (s) => {
      const before = (await chart())!;
      const [r, c] = await inside();
      await wrote("the chart is moved", () => dragCells(r, c, r + 2, c));
      const moved = (await chart())!;
      s.check(moved.from.row === before.from.row + 2 && moved.from.col === before.from.col, `the anchor moved down 2 rows (${before.from.row} → ${moved.from.row})`);
      const [r2, c2] = await inside();
      await clickCell(r2, c2);
      const g = grid();
      const geo = g.geometry.value!;
      const [box] = geo.boxes({ firstRow: moved.from.row, firstCol: moved.from.col, lastRow: moved.from.row, lastCol: moved.from.col }, g.view.value);
      const rect = g.el.getBoundingClientRect();
      const z = g.zoom?.value ?? 1;
      const cx = rect.left + g.el.clientLeft + (box.left + moved.from.dx + moved.width / 2) * z;
      const cy = rect.top + g.el.clientTop + (box.top + moved.from.dy + moved.height) * z;
      await wrote("the chart is resized", () => drag(g.el, cx, cy, cx, cy + 40 * z));
      const bigger = (await chart())!;
      s.check(bigger.height > moved.height + 25 && bigger.from.row === moved.from.row, `the chart is taller (${Math.round(moved.height)} → ${Math.round(bigger.height)} px) at the same anchor`);
      s.check(bigger.native, "it still draws natively");
      await s.shot("moved-resized");
    });

    await h.step("x-chart-edit-3", "Sửa tiêu đề biểu đồ từ menu chuột phải", "Chuột phải vào biểu đồ > Tiêu đề biểu đồ > Sửa tiêu đề biểu đồ…, gõ \"Doanh thu 2026\", Áp dụng: file có tiêu đề mới, biểu đồ vẽ tiêu đề mới và vẫn đang được chọn.", async (s) => {
      await chartMenu("chart-title-edit");
      await wrote("the title is written", () => answer("the chart title prompt", "Doanh thu 2026"));
      s.check((await xml()).includes("Doanh thu 2026"), "chart1.xml has the new title");
      const c = (await chart())!;
      s.check(atob(c.list).includes("Doanh thu 2026"), "the drawn chart shows the new title");
      await waitFor(() => chartSelected() || null, "the chart stays selected", 4000).catch(() => null);
      s.check(chartSelected(), "the chart stays selected after the write");
      await s.shot("title");
    });

    await h.step("x-chart-edit-4", "Đổi loại biểu đồ sang đường từ thanh công cụ", "Với biểu đồ đang chọn, thanh công cụ > Đổi loại biểu đồ > Đường: file có biểu đồ đường (c:lineChart) thay cho biểu đồ cột.", async (s) => {
      if (!chartSelected()) await clickCell(...(await inside()));
      await wrote("the type is written", () => pickControl("chart-type", "line"));
      const x = await xml();
      s.check(x.includes("<c:lineChart>") && !x.includes("<c:barChart>"), "chart1.xml is a line chart");
      s.check(!!(await chart())?.native, "the line chart draws natively");
      await s.shot("line");
    });

    await h.step("x-chart-edit-5", "Đổi vùng dữ liệu của chuỗi", "Thanh công cụ > Chọn dữ liệu…, gõ \"C2:C6; A2:A6\": chuỗi đọc cột Chi phí (C2:C6) với nhãn tháng. Gõ chữ không phải vùng ô thì có cảnh báo và không ghi gì.", async (s) => {
      if (!chartSelected()) await clickCell(...(await inside()));
      await pressControl("chart-data");
      await wrote("the series is written", () => answer("the select data prompt", "C2:C6; A2:A6"));
      const x = await xml();
      s.check(/!\$?C\$?2:\$?C\$?6/.test(x), "the series values read C2:C6");
      s.check(/!\$?A\$?2:\$?A\$?6/.test(x), "the categories read A2:A6");
      const v = version();
      if (!chartSelected()) await clickCell(...(await inside()));
      await pressControl("chart-data");
      await answer("the select data prompt", "doanh thu");
      await sleep(600);
      s.check(version() === v, "a text that is not a range writes nothing");
      const notice = await waitFor(() => Array.from(viewerRoot().querySelectorAll<HTMLElement>("[data-testid='canvas-notice']")).find((n) => n.textContent?.includes("doanh thu")) ?? null, "the warning", 3000).catch(() => null);
      s.check(!!notice, `a warning names the text (${notice?.textContent?.trim() ?? "none"})`);
    });

    await h.step("x-chart-edit-6", "Chú giải lên trên rồi ẩn đi", "Chuột phải vào biểu đồ > Chú giải > Phía trên: chú giải ở trên (legendPos t). Thanh công cụ > Chú giải > Không có: biểu đồ không còn chú giải.", async (s) => {
      await wrote("the legend goes on top", () => chartMenu("chart-legend-top"));
      s.check((await xml()).includes('<c:legendPos val="t"/>'), "the legend is on top");
      if (!chartSelected()) await clickCell(...(await inside()));
      await wrote("the legend is removed", () => pickControl("chart-legend", "none"));
      s.check(!(await xml()).includes("<c:legend>"), "no legend");
      await s.shot("legend");
    });

    await h.step("x-chart-edit-7", "Đặt tiêu đề trục dọc", "Chuột phải vào biểu đồ > Tiêu đề trục > Tiêu đề trục dọc…, gõ \"Triệu đồng\": trục giá trị có tiêu đề, biểu đồ vẽ chữ đó.", async (s) => {
      await chartMenu("chart-axis-value");
      await wrote("the axis title is written", () => answer("the axis title prompt", "Triệu đồng"));
      s.check((await xml()).includes("Triệu đồng"), "chart1.xml has the axis title");
      const c = (await chart())!;
      s.check(c.native && c.list.length > 0, "the chart still draws natively");
      await s.shot("axis-title");
    });

    await h.step("x-chart-edit-8", "⌘Z / ⇧⌘Z từng bước một", "⌘Z một lần: tiêu đề trục mất, chú giải vẫn ẩn. ⌘Z lần nữa: chú giải trở lại phía trên. ⇧⌘Z hai lần: về như cũ.", async (s) => {
      await clickCell(0, 0);
      await wrote("⌘Z #1", () => gridKey("z", { meta: true }));
      let x = await xml();
      s.check(!x.includes("Triệu đồng") && !x.includes("<c:legend>"), "the first ⌘Z removes only the axis title");
      await wrote("⌘Z #2", () => gridKey("z", { meta: true }));
      x = await xml();
      s.check(x.includes('<c:legendPos val="t"/>'), "the second ⌘Z brings the legend back on top");
      await wrote("⇧⌘Z #1", () => gridKey("z", { meta: true, shift: true }));
      await wrote("⇧⌘Z #2", () => gridKey("z", { meta: true, shift: true }));
      x = await xml();
      s.check(x.includes("Triệu đồng") && !x.includes("<c:legend>"), "two ⇧⌘Z redo both");
    });

    await h.step("x-chart-edit-9", "Đóng và mở lại file: mọi thay đổi còn nguyên", "Đóng tab Bieu do sua.xlsx rồi mở lại: biểu đồ đường, tiêu đề \"Doanh thu 2026\", chuỗi C2:C6, không chú giải, trục dọc \"Triệu đồng\", neo E4 và cao hơn ban đầu.", async (s) => {
      await closeFile(FILE);
      await open(FILE, S);
      const x = await xml();
      s.check(x.includes("<c:lineChart>"), "still a line chart");
      s.check(x.includes("Doanh thu 2026") && x.includes("Triệu đồng"), "the titles are kept");
      s.check(/!\$?C\$?2:\$?C\$?6/.test(x) && !x.includes("<c:legend>"), "the series and the hidden legend are kept");
      const c = (await chart())!;
      s.check(c.native && c.from.row === 3 && c.height > 310, `the chart draws at E4, ${Math.round(c.height)} px tall`);
      s.check(atob(c.list).includes("Doanh thu 2026"), "the reopened chart draws its title");
      const [r, col] = await inside();
      await clickCell(r, col);
      s.check(chartSelected(), "the reopened chart can be selected again");
      await s.shot("reopened");
    });

    /** Right-clicks the chart and reads whether menu entry `id` is ticked, then closes the menu. */
    const menuTicked = async (id: string) => {
      const [r, c] = await inside();
      const on = ticked(await menuAt(r, c, id));
      closeMenu();
      await frames(2);
      return on;
    };
    /** Opens a prompt with `open`, reads its prefilled text and cancels it. */
    const prefill = async (what: string, open: () => Promise<void>) => {
      await open();
      const f = await promptFields(what);
      const value = f.input.value;
      await answerDialog("cancel");
      await frames(2);
      return value;
    };

    await h.step(
      "x-chart-edit-11",
      "Hộp nhập mở sẵn tiêu đề, tiêu đề trục và vùng dữ liệu hiện tại",
      "Với biểu đồ vừa mở lại: Sửa tiêu đề biểu đồ… mở sẵn \"Doanh thu 2026\"; Tiêu đề trục dọc… mở sẵn \"Triệu đồng\"; Tiêu đề trục ngang… để trống; Chọn dữ liệu… mở sẵn vùng C2:C6 kèm nhãn A2:A6. Bấm Hủy ở mỗi hộp: file không đổi.",
      async (s) => {
        const v = version();
        const [r, c] = await inside();
        await clickCell(r, c);
        s.check((await prefill("the chart title prompt", () => chartMenu("chart-title-edit"))) === "Doanh thu 2026", "the title prompt opens on \"Doanh thu 2026\"");
        s.check((await prefill("the value axis prompt", () => chartMenu("chart-axis-value"))) === "Triệu đồng", "the value axis prompt opens on \"Triệu đồng\"");
        s.check((await prefill("the category axis prompt", () => chartMenu("chart-axis-category"))) === "", "the category axis prompt opens empty (no title)");
        if (!chartSelected()) await clickCell(r, c);
        const data = await prefill("the select data prompt", () => pressControl("chart-data"));
        s.check(/!\$?C\$?2:\$?C\$?6\s*;\s*.*!\$?A\$?2:\$?A\$?6$/.test(data), `the select data prompt opens on the series' ranges ("${data}")`);
        await sleep(400);
        s.check(version() === v, "Cancel writes nothing");
      },
    );

    await h.step(
      "x-chart-edit-12",
      "Menu loại biểu đồ và chú giải đánh dấu lựa chọn hiện tại",
      "Chuột phải vào biểu đồ: Đổi loại biểu đồ đánh dấu Đường (không phải Cột), Chú giải đánh dấu Không có; thanh công cụ cũng vậy. Chọn Chú giải > Phía dưới: lần mở menu sau đánh dấu Phía dưới. ⌘Z trả lại không chú giải.",
      async (s) => {
        s.check(await menuTicked("chart-type-line"), "Change chart type ticks Line");
        s.check(!(await menuTicked("chart-type-column")), "Column is not ticked");
        s.check(await menuTicked("chart-legend-none"), "Legend ticks None");
        if (!chartSelected()) await clickCell(...(await inside()));
        await control("chart-type").then(click);
        await frames(2);
        s.check(barTicked("chart-type", "line") && !barTicked("chart-type", "column"), "the bar's chart type menu ticks Line");
        closeMenu();
        await frames(2);
        await wrote("the legend goes to the bottom", () => chartMenu("chart-legend-bottom"));
        s.check((await xml()).includes('<c:legendPos val="b"/>'), "the legend is at the bottom");
        await waitFor(async () => ((await chart()) ? true : null), "the reloaded charts", 4000);
        await frames(4);
        s.check(await menuTicked("chart-legend-bottom"), "after the write the menu ticks Bottom");
        s.check(!(await menuTicked("chart-legend-none")), "None is no longer ticked");
        await s.shot("legend-ticked");
        await clickCell(0, 0);
        await wrote("⌘Z", () => gridKey("z", { meta: true }));
        s.check(!(await xml()).includes("<c:legend>"), "⌘Z hides the legend again");
      },
    );

    await h.step("x-chart-edit-10", ".xls: công cụ biểu đồ tắt kèm lý do", "Mở Bieu do.xls, chuột phải vào biểu đồ cột: các mục của menu biểu đồ bị tắt, gợi ý nói file .xls không sửa được biểu đồ và nên lưu sang .xlsx.", async (s) => {
      await open(XLS, S);
      const c = (await objects(XLS, S)).find((o) => o.kind === "chart");
      s.must(!!c, "the .xls has a chart");
      const item = await menuAt(c!.from.row + 4, c!.from.col + 2, "chart-type-bar");
      s.check(isOff(item), "Change chart type ▸ Bar is disabled");
      s.check(item.title.includes(".xls") && item.title.includes(".xlsx"), `its tip: "${item.title}"`);
      await s.shot("xls-off");
      closeMenu();
      await frames(2);
      // The format bar's chart controls are off too.
      await clickCell(c!.from.row + 4, c!.from.col + 2);
      const ctl = await testId("fb-chart-type", bar(), 3000).catch(() => null);
      s.check(!ctl || ctl.hasAttribute("disabled") || ctl.getAttribute("aria-disabled") === "true", "the bar's chart type control is off");
    });
  },
};

export default scenario;
