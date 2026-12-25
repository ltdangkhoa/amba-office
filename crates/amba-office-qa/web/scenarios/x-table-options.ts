/**
 * Table Style Options from the cell menu's Table Design submenu, against
 * the real app on the synthetic `table-design-xlsx` (`Opts`: `Nums` A1:C4 with Item, Qty 1..3,
 * Price 10/20/30, banded rows on; "below" in A5; E1 = `SUM(Nums[Price])` = 60), and the same
 * entries greyed out with the reason on a legacy .xls (`xls-structure`).
 *
 * Every writing step undoes its own writes with ⌘Z and compares the file's bytes with how it
 * found them, as in x-parity-table-menu.
 */
import { gridKey, clickCell, grid, version } from "../grid";
import { press, sleep, testId, waitFor } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes } from "../files";
import type { Harness } from "../harness";
import { notice, offReason, openXls } from "../xls";
import { BOOK, isOff, menuAt, menuWrite, rect, show, shows, tableIs, tableOf, tableWhen, text, undoAll, wrote } from "../tables";
import type { Scenario } from "../scenario";

const FILE = "desk/TableOptions.xlsx";
const XLS = "desk/Legacy.xls";
const S = "Opts";

/** The check mark of Table Design item `id` at (row, col); the menu is closed again. */
async function checkedAt(row: number, col: number, id: string): Promise<string | null> {
  const item = await menuAt(row, col, id);
  const on = item.dataset.checked ?? null;
  press("Escape", {}, document.activeElement ?? document.body);
  await sleep(200);
  await waitFor(() => !document.querySelector('[role="menu"]'), "the menu to close", 3000).catch(() => {});
  return on;
}

const reason = (ext: string) => offReason("binary_off_table_design", ext);

const IDS: Array<[string, string]> = [
  ["to-banded", "Tô xen kẽ và cột đầu"],
  ["to-header", "Tắt dòng tiêu đề"],
  ["to-xls", "File .xls: Thiết kế bảng bị tắt"],
];

const scenario: Scenario = {
  ref: "x-table-options",
  title: "Table Design options: totals row, banded rows, first column, header row; one ⌘Z each; greyed out on .xls",
  async run(h: Harness) {
    const p = await projectWith(h, "Table options QA", [
      ["table-design-xlsx", FILE],
      ["xls-structure", XLS],
    ]);
    BOOK.projectId = p.project.id;
    BOOK.file = FILE;
    BOOK.abs = p.abs(FILE);

    const opened = await h.step(
      "to-totals",
      "Dòng tổng bật / tắt",
      "Bảng Nums A1:C4, 'below' ở A5. Chuột phải B2, Thiết kế bảng > Dòng tổng: A5 = Total, C5 = 60, 'below' xuống A6. Tắt lại: A5 và C5 trống. ⌘Z hai lần trả lại file.",
      async (s) => {
        await openFromTree(FILE);
        await testId("canvas-sheet-viewer", document, 20_000);
        await waitFor(() => (grid().sheet?.() === S ? version() : null), "the sheet layout", 20_000);
        await sleep(500);
        const before = await fileBytes(BOOK.abs);
        await clickCell(1, 1);
        s.check((await checkedAt(1, 1, "table-opt-totals")) === "false", "Totals row starts unchecked");
        await menuWrite(1, 1, "table-opt-totals");
        const t = await tableWhen("Nums", S, (x) => x?.totalsRows === 1, "a totals row");
        s.must(!!t && t.totalsRows === 1 && t.range.lastRow === 4, `Nums has a totals row on A1:C5 (${show(t?.range)}, totals ${t?.totalsRows})`);
        s.check((await shows(S, 4, 0, "Total")) === "Total", `A5 reads ${await text(S, 4, 0)}`);
        s.check((await shows(S, 4, 2, "60")) === "60", `C5 shows ${await text(S, 4, 2)}`);
        s.check((await text(S, 5, 0)) === "below", `the cell below moved to A6 (${await text(S, 5, 0)})`);
        s.check((await checkedAt(1, 1, "table-opt-totals")) === "true", "Totals row is checked now");
        await s.shot("totals-on");
        await menuWrite(1, 1, "table-opt-totals");
        const off = await tableIs("Nums", S, rect(0, 0, 3, 2));
        s.check(!!off && off.totalsRows === 0, `the totals row is off: Nums on ${show(off?.range)}`);
        s.check((await shows(S, 4, 0, "")) === "" && (await text(S, 4, 2)) === "", `row 5 is empty (${await text(S, 4, 0)} / ${await text(S, 4, 2)})`);
        await undoAll(s, 2, before);
      },
    );
    if (!opened) {
      for (const [id, short] of IDS) h.skip(id, short, "", "skipped: step to-totals failed");
      return;
    }

    await h.step(
      "to-banded",
      "Tô xen kẽ và cột đầu",
      "Thiết kế bảng > Tô xen kẽ dòng (đang bật) tắt đi: styleOptions.bandedRows = false, hết sọc. Cột đầu tiên bật: firstColumn = true. ⌘Z hai lần trả lại file.",
      async (s) => {
        const before = await fileBytes(BOOK.abs);
        s.check((await checkedAt(1, 1, "table-opt-banded-rows")) === "true", "Banded rows starts checked");
        await s.shot("banded-on");
        await menuWrite(1, 1, "table-opt-banded-rows");
        const t = await tableWhen("Nums", S, (x) => x?.styleOptions?.bandedRows === false, "banded rows off");
        s.check(t?.styleOptions?.bandedRows === false, `bandedRows is ${t?.styleOptions?.bandedRows}`);
        await s.shot("banded-off");
        await menuWrite(1, 1, "table-opt-first-col");
        const f = await tableWhen("Nums", S, (x) => x?.styleOptions?.firstColumn === true, "first column on");
        s.check(f?.styleOptions?.firstColumn === true, `firstColumn is ${f?.styleOptions?.firstColumn}`);
        await wrote("⌘Z the first column", () => gridKey("z", { meta: true }));
        const u = await tableWhen("Nums", S, (x) => x?.styleOptions?.firstColumn === false, "first column off again");
        s.check(u?.styleOptions?.firstColumn === false && u.styleOptions.bandedRows === false, `one ⌘Z undoes only the first column (${JSON.stringify(u?.styleOptions)})`);
        await undoAll(s, 1, before);
      },
    );

    await h.step(
      "to-header",
      "Tắt dòng tiêu đề",
      "Thiết kế bảng > Dòng tiêu đề tắt: A1 trống, bảng thành A2:C4, E1 vẫn = 60. ⌘Z trả lại file.",
      async (s) => {
        const before = await fileBytes(BOOK.abs);
        s.check((await checkedAt(1, 1, "table-opt-header")) === "true", "Header row starts checked");
        await menuWrite(1, 1, "table-opt-header");
        const t = await tableIs("Nums", S, rect(1, 0, 3, 2));
        s.check(!!t && t.headerRows === 0, `Nums is A2:C4 without a header (${show(t?.range)}, header ${t?.headerRows})`);
        s.check((await shows(S, 0, 0, "")) === "", `A1 is empty (${await text(S, 0, 0)})`);
        s.check((await shows(S, 0, 4, "60")) === "60", `E1 keeps 60 (${await text(S, 0, 4)})`);
        await s.shot("header-off");
        await undoAll(s, 1, before);
        const back = await tableOf("Nums", S);
        s.check(!!back && back.headerRows === 1, `the header row is back (${show(back?.range)})`);
      },
    );

    await h.step(
      "to-xls",
      "File .xls: Thiết kế bảng bị tắt",
      "Mở Legacy.xls, chuột phải A1: Chèn > Bảng… bị làm mờ, chú thích nói file .xls không đổi được thiết kế bảng. ⌘T hiện thông báo đó, không ghi gì.",
      async (s) => {
        await openXls(XLS, "Tổng");
        const before = await fileBytes(p.abs(XLS));
        await clickCell(0, 0);
        const item = await menuAt(0, 0, "table-create");
        s.check(isOff(item), "Insert ▸ Table… is disabled");
        s.check(reason(".xls").has(item.title), `its tip: "${item.title}"`);
        press("Escape", {}, document.activeElement ?? document.body);
        await sleep(300);
        await clickCell(0, 0);
        await gridKey("t", { meta: true });
        const n = await waitFor(() => notice()?.textContent?.trim() || null, "the notice", 4000).catch(() => "");
        s.check(reason(".xls").has(n), `⌘T says why: "${n}"`);
        await sleep(400);
        s.check(sameBytes(await fileBytes(p.abs(XLS)), before), "nothing is written");
        await s.shot("xls");
      },
    );
  },
};

export default scenario;
