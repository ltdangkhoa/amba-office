/**
 * Insert a picture, a table and a chart from the slide toolbar, edit the
 * chart's data, duplicate a shape, on the synthetic deck (`qa_fixture` "deck-pic-pptx": six 16:9
 * slides) and a small PNG (`pic-png`) in the same project.
 *
 * Every step is a person's: the "Chèn" menu (picture picker, table grid, chart kinds), the
 * chart's right-click "Sửa dữ liệu…" dialog, ⌘D and the picture's/chart's right-click "Nhân bản",
 * and ⌘Z. After every write the objects in the file on disk (slide XML, chart parts) and the Office
 * verifier (`qa_office_check`) are checked; ⌘Z once per write takes the file back to the
 * original bytes. A file dropped from Finder needs the native drag-drop event the QA window cannot
 * send, so that path is not covered here.
 */
import { click, frames, press, sleep, testId, typeInto, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import type { Harness, StepContext } from "../harness";
import { hostCan } from "../host";
import { fileSlides, inView, pickThumb, stripShows, viewer, written } from "../slides";
import type { Scenario } from "../scenario";

const FILE = "desk/Deck.pptx";
const PNG = "desk/new.png";

interface Shape {
  id: string;
  element?: string;
  rect: { x: number; y: number; w: number; h: number };
}
interface Layout {
  width: number;
  height: number;
  slides: Array<{ shapes: Shape[] }>;
}

function menuAt(el: Element, x: number, y: number) {
  el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 2, buttons: 2 }));
}

const scenario: Scenario = {
  ref: "p-insert",
  title: "Insert picture, table and chart; chart data; duplicate a shape",
  async run(h: Harness) {
    let abs = "";
    let pid = "";
    let original: Uint8Array = new Uint8Array();
    let current: Uint8Array = new Uint8Array();
    const verdicts: string[] = [];
    let verified = 0;

    const layout = () => hostCan("slideLayout")({ projectId: pid, path: FILE }, "vi") as Promise<Layout>;
    const shapesOf = async (element: string) => (await layout()).slides[0].shapes.filter((s) => s.element === element);
    const chartData = (id: string) => hostCan("chartData")({ projectId: pid, path: FILE }, 1, Number(id));
    const slidePart = async () => (await zipPart(abs, (await fileSlides(abs))[0].part)) ?? "";
    const main = () => viewer()!.querySelector<HTMLElement>('[data-testid="slides-main"]')!;

    async function verify(s: StepContext, after: string) {
      const v = await officeVerify(abs);
      verified++;
      if (v.problems.length) verdicts.push(`${after}: ${v.problems.join("; ")}`);
      s.check(!v.problems.length, `qa_office_check passes after ${after}${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    }
    /**
     * A client point on the shape that no later (higher) shape covers: the inserted objects all
     * start centred, so a shape's own middle is often under the chart or the copy.
     */
    async function middle(shape: Shape) {
      const l = await layout();
      const all = l.slides[0].shapes;
      const above = all.slice(all.findIndex((x) => x.id === shape.id) + 1);
      const hit = (x: number, y: number) => above.some((o) => x >= o.rect.x && x <= o.rect.x + o.rect.w && y >= o.rect.y && y <= o.rect.y + o.rect.h);
      let best = { x: shape.rect.x + shape.rect.w / 2, y: shape.rect.y + shape.rect.h / 2 };
      search: for (const fy of [0.5, 0.15, 0.85, 0.3, 0.7]) {
        for (const fx of [0.5, 0.1, 0.9, 0.3, 0.7]) {
          const p = { x: shape.rect.x + shape.rect.w * fx, y: shape.rect.y + shape.rect.h * fy };
          if (!hit(p.x, p.y)) {
            best = p;
            break search;
          }
        }
      }
      const r = main().getBoundingClientRect();
      const sc = r.width / l.width;
      return { x: r.left + best.x * sc, y: r.top + best.y * sc };
    }
    /** The selection box is on `shape`: the one selected before may still have it. */
    async function selected(shape: Shape, what: string) {
      const l = await layout();
      await waitFor(() => {
        const box = inView("slide-xfrm-box")?.getBoundingClientRect();
        if (!box) return false;
        const r = main().getBoundingClientRect();
        const k = r.width / l.width;
        const [x, y] = [r.left + (shape.rect.x + shape.rect.w / 2) * k, r.top + (shape.rect.y + shape.rect.h / 2) * k];
        return Math.abs(box.left + box.width / 2 - x) < 4 && Math.abs(box.top + box.height / 2 - y) < 4 && Math.abs(box.width - shape.rect.w * k) < 8;
      }, `${what} selected`, 5000);
    }
    async function shapeMenu(shape: Shape, id: string) {
      const p = await middle(shape);
      menuAt(main(), p.x, p.y);
      const item = await waitFor(() => document.querySelector<HTMLElement>(`[data-item-id="${id}"]`), `the menu item ${id}`, 5000);
      if (item.hasAttribute("disabled")) throw new Error(`the menu item ${id} is disabled`);
      click(item);
      await frames(2);
    }
    const openInsert = async () => {
      click(await testId("slides-insert", viewer()!, 5000));
      await testId("slides-insert-menu", viewer()!, 5000);
    };
    const press1 = (key: string) => {
      (document.activeElement as HTMLElement | null)?.blur();
      const root = viewer()!;
      root.focus({ preventScroll: true });
      press(key, { meta: true }, root);
    };

    const ok = await h.step("pi-1", "Chèn → Ảnh… puts the picture in the middle of the slide", "Open the deck, choose Chèn → Ảnh… and pick the PNG: it is added centred and fitted inside the slide, selected with its handles, in one write.", async (s) => {
      const p = await projectWith(h, "Insert QA", [["deck-pic-pptx", FILE], ["pic-png", PNG]]);
      abs = p.abs(FILE);
      pid = p.project.id;
      await openFromTree(FILE);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(6, 20_000);
      original = await fileBytes(abs);
      current = original;
      await pickThumb(0);
      const was = (await shapesOf("picture")).length;
      await openInsert();
      await hostCan("pickPicture")(PNG, async () => click(await testId("slides-insert-picture", viewer()!, 5000)));
      current = await written(abs, current, 6, "the inserted picture");
      const l = await layout();
      const pics = await shapesOf("picture");
      s.check(pics.length === was + 1, `one picture more on slide 1 (${was} -> ${pics.length})`);
      const r = pics[pics.length - 1].rect;
      s.check(r.x >= 0 && r.y >= 0 && r.x + r.w <= l.width + 1 && r.y + r.h <= l.height + 1, `the picture is inside the slide (${Math.round(r.x)},${Math.round(r.y)} ${Math.round(r.w)}x${Math.round(r.h)} of ${l.width}x${l.height})`);
      s.check(Math.abs(r.x + r.w / 2 - l.width / 2) < 3 && Math.abs(r.y + r.h / 2 - l.height / 2) < 3, "the picture is centred on the slide");
      await selected(pics[pics.length - 1], "the new picture");
      s.check(!!inView("slide-xfrm-handle-se"), "the new picture has its resize handles");
      await verify(s, "insert picture");
      await s.shot();
    });
    if (!ok) {
      for (const [id, short] of [["pi-1b", "Duplicate picture"], ["pi-2", "Table"], ["pi-3", "Chart"], ["pi-4", "Chart data"], ["pi-5", "Duplicate"], ["pi-6", "Reopen"], ["pi-7", "⌘Z"], ["pi-8", "Verifier"]]) h.skip(id, short, "", "skipped: step pi-1 failed");
      return;
    }

    await h.step("pi-1b", "⌘D copies the selected picture", "With the new picture still selected, press ⌘D: a second picture with its own id appears, selected, in one write. (Later inserts start centred and cover it, so it is duplicated before them.)", async (s) => {
      press1("d");
      current = await written(abs, current, 6, "the duplicated picture");
      const pics = await shapesOf("picture");
      const ids = pics.map((x) => x.id);
      s.check(ids.length === 2, `two pictures on slide 1 (${ids.length})`);
      s.check(new Set(ids).size === 2, `the copy has its own id (${ids.join(",")})`);
      await selected(pics[pics.length - 1], "the copy");
      await verify(s, "duplicate picture");
      await s.shot();
    });

    await h.step("pi-2", "Chèn → Bảng inserts the grid you hover", "Open Chèn, hover 3 rows × 4 columns in the table grid (the size is shown) and click: a 3 × 4 table in the deck's table style is on the slide, selected.", async (s) => {
      await openInsert();
      const cell = await testId("slides-insert-table-3x4", viewer()!, 5000);
      cell.dispatchEvent(new PointerEvent("pointerenter", { bubbles: true, pointerType: "mouse" }));
      await frames(2);
      s.check((inView("slides-insert-table-size")?.textContent ?? "").trim() === "3 × 4", `the grid says "${inView("slides-insert-table-size")?.textContent?.trim()}"`);
      click(cell);
      current = await written(abs, current, 6, "the inserted table");
      const tables = await shapesOf("table");
      s.must(tables.length === 1, "one table on slide 1");
      const xml = await slidePart();
      s.check((xml.match(/<a:tr[ >]/g) ?? []).length === 3 && (xml.match(/<a:gridCol /g) ?? []).length === 4, "the table in the file has 3 rows and 4 columns");
      s.check(/<a:tableStyleId>\{[0-9A-F-]+\}<\/a:tableStyleId>/i.test(xml), "the table has a table style id");
      await selected(tables[0], "the new table");
      await verify(s, "insert table");
      await s.shot();
    });

    await h.step("pi-3", "Chèn → Biểu đồ adds a chart with 3 × 2 sample data", "Open Chèn and choose the column chart: a native chart with an embedded workbook, 3 categories and 2 series, is on the slide, selected.", async (s) => {
      await openInsert();
      click(await testId("slides-insert-chart-column", viewer()!, 5000));
      current = await written(abs, current, 6, "the inserted chart");
      const charts = await shapesOf("chart");
      s.must(charts.length === 1, "one chart on slide 1");
      s.check(!!(await zipPart(abs, "ppt/charts/chart1.xml")), "the file has ppt/charts/chart1.xml");
      const d = await chartData(charts[0].id);
      s.check(d.editable && d.data.categories.length === 3 && d.data.series.length === 2 && d.data.series.every((x) => x.values.length === 3), `the chart has 3 categories and 2 series (${d.data.categories.length} x ${d.data.series.length})`);
      await selected(charts[0], "the new chart");
      await verify(s, "insert chart");
      await s.shot();
    });

    await h.step("pi-4", "Right-click chart → Sửa dữ liệu… rewrites its data", "Right-click the chart, open its data grid, type 9 into the first value and save: the chart in the file has 9 there and keeps its other values.", async (s) => {
      const chart = (await shapesOf("chart"))[0];
      await shapeMenu(chart, "shape-chart-data");
      await testId("slides-chart-data", document, 5000);
      const cell = await waitFor(() => document.querySelector<HTMLInputElement>('[data-testid="slides-chart-cell-0-0"]'), "the first value cell", 5000);
      const kept = (await chartData(chart.id)).data.series[1].values;
      typeInto(cell, "9");
      await frames(2);
      click(await testId("slides-chart-save", document, 5000));
      current = await written(abs, current, 6, "the chart data");
      const d = (await chartData(chart.id)).data;
      s.check(d.series[0].values[0] === 9, `the first value is ${d.series[0].values[0]}`);
      s.check(JSON.stringify(d.series[1].values) === JSON.stringify(kept), "the second series is unchanged");
      await verify(s, "chart data");
      await s.shot();
    });

    await h.step("pi-5", "Nhân bản copies a chart", "Right-click the chart and choose Nhân bản: a second chart with its own part appears.", async (s) => {
      await shapeMenu((await shapesOf("chart"))[0], "shape-duplicate");
      current = await written(abs, current, 6, "the duplicated chart");
      s.check((await shapesOf("chart")).length === 2, "two charts on slide 1");
      s.check(!!(await zipPart(abs, "ppt/charts/chart2.xml")), "the copy has its own chart part (chart2.xml)");
      await verify(s, "duplicate chart");
      await s.shot();
    });

    await h.step("pi-6", "Reopening the deck shows the objects", "A fresh read of the file on disk: two pictures, one table and two charts on slide 1.", async (s) => {
      const l = await layout();
      const count = (e: string) => l.slides[0].shapes.filter((x) => x.element === e).length;
      s.check(count("picture") === 2 && count("table") === 1 && count("chart") === 2, `picture ${count("picture")}, table ${count("table")}, chart ${count("chart")}`);
      s.check(sameBytes(await fileBytes(abs), current), "the file on disk is the last written one");
    });

    await h.step("pi-7", "⌘Z after each write restores the original bytes", "⌘Z once per write (picture, its copy, table, chart, chart data, chart copy = 6): each press changes the file, the last one makes it byte-identical to the original.", async (s) => {
      let presses = 0;
      while (!sameBytes(current, original) && presses < 10) {
        press1("z");
        presses++;
        current = await written(abs, current, 6, `⌘Z ${presses}`);
        await verify(s, `⌘Z ${presses}`);
        await sleep(100);
      }
      s.check(presses === 6, `six writes took six ⌘Z (${presses})`);
      s.check(sameBytes(current, original), `the file is byte-identical to the original (${current.length} vs ${original.length} bytes)`);
      s.check((await shapesOf("table")).length + (await shapesOf("chart")).length === 0, "no table or chart is left on slide 1");
    });

    await h.step("pi-8", "qa_office_check passes after each write", "After every write above the Office verifier passes on the file on disk.", async (s) => {
      s.must(verified > 0, `the verifier ran ${verified} times`);
      s.check(!verdicts.length, verdicts.length ? `verifier problems: ${verdicts.join(" | ")}` : "the verifier passed after every write");
    });
  },
};

export default scenario;
