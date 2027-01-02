/**
 * A new chart of the selected cells, against the real app, on the synthetic `chart-edit-xlsx` (sheet `Biểu đồ`: Tháng /
 * Doanh thu / Chi phí over A1:C6 and one chart). Every check reads the chart part of the file on disk or the charts that
 * the app draws.
 */
import { byTestId, clickAt, frames, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { cellPoint, clickCell, dragCells, grid, gridKey, nextVersion, pickControl, version } from "../grid";
import type { Harness } from "../harness";
import { host, type QaChart } from "../host";
import type { Scenario } from "../scenario";

const FILE = "desk/Bieu do moi.xlsx";
const S = "Biểu đồ";

const scenario: Scenario = {
  ref: "x-chart-new",
  title: "A new chart of the selected cells",
  async run(h: Harness) {
    const p = await projectWith(h, "New chart QA", [["chart-edit-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const charts = async () => (await host().charts({ projectId: p.project.id, path: FILE, sheet: S }, "en")).charts.filter((c) => c.kind === "chart");
    const xml = async (n: number) => (await zipPart(abs, `xl/charts/chart${n}.xml`)) ?? "";
    const selected = () => (grid() as unknown as { drawing?: () => QaChart | null }).drawing?.() ?? null;
    /** The ranges that the series read: names, categories and values in order. */
    const reads = (x: string) => [...x.matchAll(/<c:f>([^<]*)<\/c:f>/g)].map((m) => m[1].replace(/.*!/, "").replace(/\$/g, ""));
    const draw = async (type: string) => {
      const before = version();
      await pickControl("insertChart", type);
      await nextVersion(before, `the ${type} chart`, 20_000);
      await frames(4);
    };
    let first: Uint8Array;

    await h.step("x-chart-new-1", "A column chart of a table", "Open Bieu do moi.xlsx, press B3, then Insert, Chart, Column: a chart of both columns shows beside the cells and is selected. ⌘Z takes it away.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 30_000);
      first = await fileBytes(abs);
      await clickCell(2, 1);
      await draw("column");
      s.check(reads(await xml(2)).join(" ") === "B1 A2:A6 B2:B6 C1 A2:A6 C2:C6", `the chart reads ${reads(await xml(2)).join(" ")}`);
      await waitFor(() => selected()?.kind === "chart" && selected()!.anchor === 1, "the new chart selected", 8000);
      const all = await charts();
      s.check(all.length === 2 && all[1].native && atob(all[1].list).includes("Chi ph"), "the chart draws, with the names of its series");
      s.check(all[1].from.col > 2, `it lies beside the cells, from column ${all[1].from.col + 1}`);
      await sleep(300);
      await s.shot("column");
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, `the file is sound ${v.problems.join("; ")}`);
      const before = version();
      await clickCell(20, 0);
      await gridKey("z", { meta: true });
      await nextVersion(before, "the undo", 15_000);
      s.check(sameBytes(await fileBytes(abs), first), "⌘Z gives the file back");
    });

    await h.step("x-chart-new-2", "A pie of two ranges", "Select A1:A6, and C1:C6 with ⌘. Insert, Chart, Pie: one series, Chi phí, with the months as names and its name as the title. Then a doughnut and a scatter chart.", async (s) => {
      await dragCells(0, 0, 5, 0);
      const at = cellPoint(0, 2);
      clickAt(at.x, at.y, { meta: true }, grid().el);
      await frames(2);
      await clickCell(5, 2, true);
      await draw("pie");
      const pie = await xml(2);
      s.check(pie.includes("<c:pieChart>") && reads(pie).join(" ") === "C1 A2:A6 C2:C6", `the pie reads ${reads(pie).join(" ")}`);
      s.check(/<a:t>Chi phí<\/a:t>/.test(pie), "its title is the name of the series");
      await sleep(300);
      await s.shot("pie");
      for (const [n, type, group] of [[3, "doughnut", "doughnutChart"], [4, "scatter", "scatterChart"]] as const) {
        await clickCell(2, 1);
        await draw(type);
        s.check((await xml(n)).includes(`<c:${group}>`), `a ${type} chart is in the file`);
        await sleep(300);
        await s.shot(type);
      }
      const all = await charts();
      s.check(all.length === 4 && all.every((c) => c.native), "all are drawn");
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, `the file is sound ${v.problems.join("; ")}`);
    });

    await h.step("x-chart-new-3", "Cells without numbers", "Select A2:A6 and choose a line chart: the editor says that there are no numbers, and writes nothing.", async (s) => {
      const before = await fileBytes(abs);
      await dragCells(1, 0, 5, 0);
      await pickControl("insertChart", "line");
      await waitFor(() => /no numbers/i.test(document.body.innerText) || null, "the notice", 8000);
      s.check(sameBytes(await fileBytes(abs), before), "nothing was written");
      s.check(!byTestId("canvas-cell-editor"), "no cell is open");
    });
  },
};
export default scenario;
