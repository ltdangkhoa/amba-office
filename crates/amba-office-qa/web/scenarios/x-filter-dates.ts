/**
 * The filter list of a column with dates: years, months and days, against the real app, on the
 * synthetic `filter-dates-xlsx` (sheet "Nhật ký": Ngày, Việc in the rows 2 to 7). Every check reads
 * the file on disk.
 */
import { menuItem } from "../cellMenu";
import { byTestId, click, clickAt, frames, press, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { cellPoint, clickCell, grid, gridKey, nextVersion, version, viewerRoot } from "../grid";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";

const FILE = "desk/Nhat-ky.xlsx";

const scenario: Scenario = {
  ref: "x-filter-dates",
  title: "Filter dates by year, month and day",
  async run(h: Harness) {
    const p = await projectWith(h, "Filter dates QA", [["filter-dates-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const root = () => viewerRoot() as HTMLElement;
    const xml = async () => (await zipPart(abs, "xl/worksheets/sheet1.xml")) ?? "";
    const hidden = async () =>
      [...(await xml()).matchAll(/<row\b[^>]*>/g)]
        .filter(([tag]) => /\bhidden="(1|true)"/.test(tag))
        .map(([tag]) => /\br="(\d+)"/.exec(tag)![1])
        .join(",");
    const written = async (what: string, act: () => unknown) => {
      const before = version();
      await act();
      await nextVersion(before, what, 20_000);
      await frames(3);
    };
    const items = () => [...root().querySelectorAll<HTMLElement>('[data-testid="canvas-filter-item"]')];
    const keys = () => items().map((e) => e.dataset.date ?? e.dataset.kind).join(" ");
    const item = (key: string) => waitFor(() => items().find((e) => e.dataset.date === key), `${key} in the list`, 8000);
    const openDate = async (key: string) => {
      click((await item(key)).querySelector<HTMLElement>('[data-testid="canvas-filter-open-date"]')!);
      await frames(2);
    };
    const openList = async () => {
      const b = await waitFor(() => root().querySelector<HTMLElement>('[data-testid="canvas-filter-btn"][data-col="0"]'), "the button of Ngày", 8000);
      const r = b.getBoundingClientRect();
      clickAt(r.left + r.width / 2, r.top + r.height / 2);
      await item("2026");
    };
    const ok = async () => click(await testId("canvas-filter-ok", root(), 5000));
    const sees = async (s: StepContext, want: string, what: string) => {
      const got = await hidden();
      s.check(got === want, `${what}: the hidden rows are ${got || "none"}`);
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, `${what}: the file is sound${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
    };
    let first: Uint8Array;

    await h.step("x-filter-dates-1", "A month goes", "Open Nhat-ky.xlsx, press Ctrl+Shift+L, press the button of Ngày: 2026, 2025 and \"chưa rõ\" are listed. Open 2026, untick month 10, OK: the rows 5 and 6 go.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 30_000);
      first = await fileBytes(abs);
      await clickCell(2, 1);
      await written("the filter turned on", () => press("L", { ctrl: true, shift: true }, grid().el));
      await openList();
      s.check(keys() === "all 2026 2025 item", `the list is ${keys()}`);
      await openDate("2026");
      s.check(keys() === "all 2026 2026-01 2026-10 2025 item", `2026 opened: ${keys()}`);
      await openDate("2026-10");
      s.check(keys() === "all 2026 2026-01 2026-10 2026-10-03 2025 item", `month 10 opened, its day once: ${keys()}`);
      click(await item("2026-10"));
      await frames(2);
      await s.shot("dates");
      await written("the filter", ok);
      await sees(s, "5,6", "without October");
      const x = await xml();
      s.check(x.includes('<dateGroupItem year="2025" dateTimeGrouping="year"/>') && x.includes('<dateGroupItem year="2026" month="1" dateTimeGrouping="month"/>'), "the file keeps the year 2025 and January 2026");
    });

    await h.step("x-filter-dates-2", "Opened again, one day", "Press the button again: 2026 is ticked in part. Search 20/01, OK: row 4 alone stays.", async (s) => {
      await openList();
      const box = (await item("2026")).querySelector("input")!;
      s.check(box.indeterminate && !box.checked, "2026 is ticked in part");
      const search = (await testId("canvas-filter-search", root(), 5000)) as HTMLInputElement;
      search.value = "20/01";
      search.dispatchEvent(new Event("input", { bubbles: true }));
      await frames(2);
      s.check(keys() === "all 2026 2026-01 2026-01-20", `the search finds the day: ${keys()}`);
      await written("the filter", ok);
      await sees(s, "2,3,5,6,7", "20 January");
    });

    await h.step("x-filter-dates-3", "By a cell, and undo", "Press ⌘Z until the file is as it was. Right-click 03/10/2026, Filter by this cell's value: the rows 5 and 6 stay, as the same day; one ⌘Z takes it away.", async (s) => {
      for (let i = 0; i < 3; i++) await written(`undo ${i + 1}`, () => gridKey("z", { meta: true }));
      s.check(sameBytes(await fileBytes(abs), first), "the file is as it was opened");
      await clickCell(4, 0);
      const { x, y } = cellPoint(4, 0);
      grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 2, buttons: 2 }));
      await written("the filter by the cell", async () => click(await menuItem("filter-by-cell")));
      await sees(s, "2,3,4,7", "the day of the cell");
      await waitFor(() => byTestId("canvas-filter-btn", root()), "the filter's buttons", 8000);
      await written("the undo", () => gridKey("z", { meta: true }));
      s.check(sameBytes(await fileBytes(abs), first), "one undo takes all of it away");
    });
  },
};

export default scenario;
