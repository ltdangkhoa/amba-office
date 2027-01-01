/**
 * Filters by a part of a text, between two values and by a cell, all criteria cleared at once and the
 * filter applied again, against the real app, on the synthetic `sort-filter2-xlsx` (sheet "Sổ chi":
 * Mã, Diễn giải, Số tiền, Ngày, Nhóm in the rows 2 to 7). Every check reads the file on disk.
 */
import { menuItem } from "../cellMenu";
import { byTestId, click, clickAt, frames, press, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { cellPoint, clickCell, grid, gridKey, nextVersion, version, viewerRoot } from "../grid";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";
import { typeCell } from "../xls";

const FILE = "desk/So-chi.xlsx";

const scenario: Scenario = {
  ref: "x-filter-text",
  title: "Filter by text, between, by a cell; clear all and apply again",
  async run(h: Harness) {
    const p = await projectWith(h, "Filter text QA", [["sort-filter2-xlsx", FILE]]);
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
    const field = (id: string) => testId(`canvas-filter-rule-${id}`, root(), 5000) as Promise<HTMLInputElement>;
    const set = async (id: string, value: string) => {
      const e = await field(id);
      e.value = value;
      e.dispatchEvent(new Event(e.tagName === "SELECT" ? "change" : "input", { bubbles: true }));
      await frames(1);
    };
    /** Opens the rule form of column `col` with its button. */
    const openRule = async (col: number) => {
      const b = await waitFor(() => root().querySelector<HTMLElement>(`[data-testid="canvas-filter-btn"][data-col="${col}"]`), `the button of column ${col}`, 8000);
      const r = b.getBoundingClientRect();
      clickAt(r.left + r.width / 2, r.top + r.height / 2);
      click(await testId("canvas-filter-rule-open", root(), 8000));
      await field("ok");
    };
    const ok = async () => click(await field("ok"));
    const menuOn = async (row: number, col: number) => {
      await clickCell(row, col);
      const { x, y } = cellPoint(row, col);
      grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 2, buttons: 2 }));
    };
    const sees = async (s: StepContext, want: string, what: string) => {
      const got = await hidden();
      s.check(got === want, `${what}: the hidden rows are ${got || "none"}`);
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, `${what}: the file is sound${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
    };
    let first: Uint8Array;

    await h.step("x-filter-text-1", "Contains", "Open So-chi.xlsx, press Ctrl+Shift+L. At the button of Diễn giải choose Text filters, \"contains\", type \"nh\", OK: only Thuê nhà stays. Opened again, the form shows what was typed.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 30_000);
      first = await fileBytes(abs);
      await clickCell(2, 1);
      await written("the filter turned on", () => press("L", { ctrl: true, shift: true }, grid().el));
      await openRule(1);
      s.check((await field("op1")).value === "contains", "a text starts with \"contains\"");
      await set("val1", "nh");
      await s.shot("text form");
      await written("the text filter", ok);
      await sees(s, "2,4,5,6,7", "contains nh");
      s.check((await xml()).includes('<customFilter val="*nh*"/>'), "the file keeps the pattern *nh*");
      await openRule(1);
      s.check((await field("op1")).value === "contains" && (await field("val1")).value === "nh", "the form reads it back");
      await set("op1", "notBeginsWith");
      await set("val1", "đ");
      await written("the second text filter", ok);
      await sees(s, "5", "does not begin with đ");
    });

    await h.step("x-filter-text-2", "Clear all filters", "Filter Số tiền between 800 and 1500 too: the rows 6 and 7 stay. Right-click, Clear all filters: every row is back and the buttons stay.", async (s) => {
      await openRule(2);
      await set("mode", "between");
      await set("from", "1500");
      await set("to", "800");
      await s.shot("between");
      await written("the number filter", ok);
      await sees(s, "2,3,4,5", "between 800 and 1500");
      await menuOn(5, 1);
      await written("the cleared filters", async () => click(await menuItem("filter-clear-all")));
      await sees(s, "", "all cleared");
      s.check((await xml()).includes('<autoFilter ref="A1:E7"/>'), "the filter stays on");
    });

    await h.step("x-filter-text-3", "By the cell's value, and apply again", "Right-click Doanh thu in Nhóm, Filter by this cell's value: the rows 4 and 6 stay. Type Chi phí over E4, right-click, Apply the filter again: row 6 alone stays.", async (s) => {
      await menuOn(3, 4);
      await menuItem("filter-by-cell");
      await s.shot("menu");
      await written("the filter by the cell", async () => click(await menuItem("filter-by-cell")));
      await sees(s, "2,3,5,7", "by the cell");
      await written("the typed text", () => typeCell(3, 4, "Chi phí"));
      await sees(s, "2,3,5,7", "after typing");
      await menuOn(5, 4);
      await written("the filter applied again", async () => click(await menuItem("filter-reapply")));
      await sees(s, "2,3,4,5,7", "applied again");
    });

    await h.step("x-filter-text-4", "Without a filter, and undo", "Press ⌘Z until the file is as it was. Right-click C02's Chi phí, Filter by this cell's value: the filter comes on and hides the rows 4 and 6 in one step; one ⌘Z takes it away.", async (s) => {
      for (let i = 0; i < 8; i++) await written(`undo ${i + 1}`, () => gridKey("z", { meta: true }));
      s.check(sameBytes(await fileBytes(abs), first), "the file is as it was opened");
      await menuOn(2, 4);
      await written("the filter by the cell", async () => click(await menuItem("filter-by-cell")));
      await sees(s, "4,6", "by the cell without a filter");
      await waitFor(() => byTestId("canvas-filter-btn", root()), "the filter's buttons", 8000);
      await written("the undo", () => gridKey("z", { meta: true }));
      s.check(sameBytes(await fileBytes(abs), first), "one undo takes all of it away");
    });
  },
};

export default scenario;
