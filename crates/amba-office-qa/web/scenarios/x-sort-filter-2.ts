/**
 * More of sort and AutoFilter against the real app on the synthetic `sort-filter2-xlsx` (sheet
 * "Sổ chi", header A1:E1: Mã, Diễn giải, Số tiền, Ngày, Nhóm; rows 2–7 with amounts 500,
 * 12.000, 3.500, 800, 1.500, 1.000; A3 "C02" links to a contract, B3 has a note). A person
 * drives the ▾ popover and its "Lọc số…" form; the last step uses `filter-variants-xlsx` (case and
 * space variants and blanks in one column); every check on a write reads the file on disk.
 */
import { byTestId, click, frames, press, testId, typeInto, waitFor } from "../dom";
import { officeVerify, openFromTree, projectWith, zipPart } from "../files";
import { clickCell, displayed, grid, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";

const FILE = "desk/So-chi.xlsx";
const FILE2 = "desk/Hang.xlsx";
const SHEET = "Sổ chi";
const SHEET_XML = "xl/worksheets/sheet1.xml";
const BOOK_XML = "xl/workbook.xml";
const FILTER_DB = "_xlnm._FilterDatabase";

const root = () => viewerRoot() as HTMLElement;
const button = (col: number) => root().querySelector<HTMLElement>(`[data-testid="canvas-filter-btn"][data-col="${col}"]`);
const buttons = () => Array.from(root().querySelectorAll<HTMLElement>('[data-testid="canvas-filter-btn"]'));
const popover = () => byTestId("canvas-filter-popover", root());
const items = () => Array.from(root().querySelectorAll<HTMLElement>('[data-testid="canvas-filter-item"]'));

async function part(abs: string, name: string): Promise<string> {
  return (await zipPart(abs, name)) ?? "";
}

/** 1-based rows of the sheet XML marked hidden. */
function hiddenRows(xml: string): number[] {
  return Array.from(xml.matchAll(/<row\b[^>]*>/g))
    .map((m) => m[0])
    .filter((tag) => /\bhidden="(1|true)"/.test(tag))
    .map((tag) => Number(/\br="(\d+)"/.exec(tag)?.[1] ?? 0));
}

async function verified(s: StepContext, abs: string, what: string) {
  const v = await officeVerify(abs);
  s.check(v.problems.length === 0, `${what}: the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
}

/** Clicks the ▾ of column `col` and waits for its values. */
async function openButton(col: number) {
  const b = await waitFor(() => button(col), `the ▾ of column ${col}`, 8000);
  click(b);
  await waitFor(() => popover() && items().length > 1 && items(), "the filter popover's values", 8000);
}

function choose(sel: HTMLSelectElement, value: string) {
  sel.value = value;
  sel.dispatchEvent(new Event("change", { bubbles: true }));
}

const scenario: Scenario = {
  ref: "x-sort-filter-2",
  title: "Number filter, cross-column value list, comment and link follow a sort, _FilterDatabase",
  async run(h: Harness) {
    const p = await projectWith(h, "Sort filter 2 QA", [["sort-filter2-xlsx", FILE], ["filter-variants-xlsx", FILE2]]);
    const abs = p.abs(FILE);
    const abs2 = () => p.abs(FILE2);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: SHEET };

    const filtered = await h.step(
      "x-sort-filter2-1",
      "Lọc số > 1000 ẩn đúng các dòng",
      "Mở So-chi.xlsx, bấm Ctrl+Shift+L, bấm ▾ ở cột Số tiền, chọn \"Lọc số…\", điều kiện \"lớn hơn\" 1000, bấm OK: các dòng 2, 5, 7 (500, 800, 1.000) bị ẩn trong file; autoFilter ghi customFilters greaterThan 1000; workbook có tên ẩn _xlnm._FilterDatabase.",
      async (s) => {
        await openFromTree(FILE);
        await testId("canvas-sheet-viewer", document, 20_000);
        await waitFor(() => version(), "the sheet layout", 20_000);
        await clickCell(2, 2);
        let prev = version();
        press("L", { ctrl: true, shift: true }, grid().el);
        await settle(prev, "the filter turned on");
        await waitFor(() => buttons().length === 5, "five ▾ buttons", 8000);
        // The entry's words are checked in this language, whichever one the app is in.
        const before = host().setLanguage("vi");
        let open: HTMLElement;
        try {
          await openButton(2);
          open = await testId("canvas-filter-rule-open", root(), 5000);
          s.check(open.dataset.kind === "number" && /Lọc số/.test(open.textContent ?? ""), `the popover offers "${open.textContent?.trim()}" on a number column`);
        } finally {
          host().setLanguage(before);
        }
        click(open);
        const form = await testId("canvas-filter-rule", root(), 5000);
        const bg = getComputedStyle(popover()!).backgroundColor;
        s.check(!/rgba\(.*,\s*0\)$/.test(bg) && bg !== "transparent", `the popover has a solid background (${bg})`);
        choose(byTestId("canvas-filter-rule-op1", form) as HTMLSelectElement, "greaterThan");
        typeInto(byTestId("canvas-filter-rule-val1", form) as HTMLInputElement, "1000");
        await frames(2);
        await s.shot("number-filter");
        prev = version();
        click(byTestId("canvas-filter-rule-ok", form)!);
        await settle(prev, "the number filter");
        const xml = await part(abs, SHEET_XML);
        const hidden = hiddenRows(xml);
        s.check(hidden.join(",") === "2,5,7", `hidden rows in the file: ${hidden.join(", ") || "none"}`);
        s.check(/<filterColumn colId="2"><customFilters><customFilter operator="greaterThan" val="1000"\/><\/customFilters><\/filterColumn>/.test(xml), "the file holds customFilters greaterThan 1000 on column C");
        const book = await part(abs, BOOK_XML);
        s.check(new RegExp(`<definedName name="${FILTER_DB}" localSheetId="0" hidden="1">'Sổ chi'!\\$A\\$1:\\$E\\$7</definedName>`).test(book), "workbook.xml has the hidden _xlnm._FilterDatabase over A1:E7");
        await waitFor(() => button(2)?.dataset.filtered === "1", "the funnel on C", 6000).catch(() => false);
        s.check(button(2)?.dataset.filtered === "1", "the ▾ of column C shows the funnel");
        await verified(s, abs, "after the number filter");
      },
    );
    if (!filtered) {
      for (const id of ["x-sort-filter2-2", "x-sort-filter2-3", "x-sort-filter2-4", "x-sort-filter2-5"]) h.skip(id, id, "", "skipped: step x-sort-filter2-1 failed");
      return;
    }

    await h.step("x-sort-filter2-2", "Danh sách ▾ chỉ còn giá trị đang hiện", "Khi cột Số tiền đang lọc, bấm ▾ ở cột Mã: danh sách chỉ có C02, T01, T02 (các dòng còn hiện), không có C01, C03, C04. Bấm Huỷ.", async (s) => {
      await openButton(0);
      const texts = items()
        .filter((e) => e.dataset.kind === "item")
        .map((e) => e.textContent?.trim() ?? "");
      s.check(texts.join(",") === "C02,T01,T02", `the list of Mã shows ${texts.join(", ")}`);
      s.check(!items().some((e) => e.dataset.kind === "blank"), "no (Trống) entry: no visible row is empty");
      await s.shot("cross-column");
      click(byTestId("canvas-filter-cancel", root())!);
      await waitFor(() => !popover(), "the popover to close", 4000);
    });

    await h.step("x-sort-filter2-3", "Sắp xếp: ghi chú và liên kết đi theo dòng", "Bấm ▾ ở cột Số tiền, chọn \"Sắp xếp A → Z\": dòng C02 (12.000) chuyển từ dòng 3 xuống dòng 6; trong file ghi chú nằm ở B6 và liên kết ở A6, các dòng ẩn giữ nguyên chỗ.", async (s) => {
      await openButton(2);
      const prev = version();
      click(byTestId("canvas-filter-sort-asc", root())!);
      await settle(prev, "the sort");
      const t = await displayed(f, 1, 0, 6, 3);
      const codes = [2, 3, 4, 5, 6, 7].map((r) => t.get(`A${r}`)?.text ?? "");
      s.check(codes.join(",") === "C01,T02,T01,C03,C02,C04", `rows 2–7 read ${codes.join(", ")}`);
      const xml = await part(abs, SHEET_XML);
      s.check(/<hyperlink ref="A6" r:id="rId\d+"\/>/.test(xml), "the link of C02 is on A6");
      s.check(!/<hyperlink ref="A3"/.test(xml), "no link is left on A3");
      const comments = await part(abs, "xl/comments1.xml");
      s.check(/<comment ref="B6"/.test(comments) && !/<comment ref="B3"/.test(comments), "the note of C02 is on B6");
      const vml = await part(abs, "xl/drawings/vmlDrawing1.vml");
      s.check(/<x:Row>5<\/x:Row>/.test(vml), "the note's shape is on row 6");
      s.check(hiddenRows(xml).join(",") === "2,5,7", `hidden rows stay: ${hiddenRows(xml).join(", ")}`);
      await verified(s, abs, "after the sort");
      await s.shot("sorted");
    });

    await h.step("x-sort-filter2-4", "Tắt bộ lọc: xoá _FilterDatabase", "Bấm Ctrl+Shift+L: file không còn autoFilter, không còn dòng ẩn, và workbook.xml không còn tên _xlnm._FilterDatabase.", async (s) => {
      await clickCell(2, 1);
      const prev = version();
      press("L", { ctrl: true, shift: true }, grid().el);
      await settle(prev, "the filter turned off");
      const xml = await part(abs, SHEET_XML);
      s.check(!xml.includes("autoFilter"), "the sheet has no autoFilter");
      s.check(hiddenRows(xml).length === 0, `hidden rows: ${hiddenRows(xml).join(", ") || "none"}`);
      const book = await part(abs, BOOK_XML);
      s.check(!book.includes(FILTER_DB), "workbook.xml has no _xlnm._FilterDatabase");
      await waitFor(() => buttons().length === 0, "the ▾ buttons to go", 6000).catch(() => false);
      s.check(buttons().length === 0, "the ▾ buttons are gone");
      await verified(s, abs, "with the filter off");
    });

    await h.step(
      "x-sort-filter2-5",
      "Danh sách ▾ gộp chữ hoa/thường và khoảng trắng",
      "Mở Hang.xlsx (cột Hãng: Cola, \"Cola \", COLA, 3STAR, 3Star, ô trống, \"   \"), bấm Ctrl+Shift+L rồi ▾ ở cột Hãng: danh sách chỉ có 3STAR và Cola (mỗi giá trị một dòng) và một dòng (Trống), không có dòng nào rỗng. Bỏ chọn 3STAR và (Trống), OK: các dòng 5–8 bị ẩn, ba dòng Cola còn hiện. Mở lại ▾: Cola được chọn, 3STAR và (Trống) không.",
      async (s) => {
        await openFromTree(FILE2);
        await waitFor(() => version(), "the sheet layout", 20_000);
        await clickCell(1, 0);
        let prev = version();
        press("L", { ctrl: true, shift: true }, grid().el);
        await settle(prev, "the filter turned on");
        await waitFor(() => buttons().length === 2, "two ▾ buttons", 8000);
        await openButton(0);
        const kinds = () => items().filter((e) => e.dataset.kind !== "all");
        const texts = kinds().map((e) => (e.dataset.kind === "blank" ? "(blank)" : (e.textContent ?? "")));
        s.check(texts.length === 3 && texts.includes("(blank)"), `the list holds ${texts.length} entries: ${JSON.stringify(texts)}`);
        const names = kinds().filter((e) => e.dataset.kind === "item").map((e) => e.textContent ?? "");
        s.check(names.join("|") === "3STAR|Cola", `the entries are ${JSON.stringify(names)}, one per value, trimmed`);
        s.check(kinds().every((e) => e.dataset.kind === "blank" || (e.textContent ?? "").trim() !== ""), "no entry is empty");
        for (const e of kinds().filter((x) => x.dataset.kind === "blank" || x.textContent?.trim() === "3STAR")) click(e);
        await frames(2);
        prev = version();
        click(byTestId("canvas-filter-ok", root())!);
        await settle(prev, "the filter");
        const xml = await part(abs2(), SHEET_XML);
        s.check(hiddenRows(xml).join(",") === "5,6,7,8", `hidden rows in the file: ${hiddenRows(xml).join(", ") || "none"}`);
        await openButton(0);
        const state = kinds().map((e) => `${e.dataset.kind === "blank" ? "(blank)" : e.textContent?.trim()}:${e.getAttribute("aria-selected")}`);
        s.check(state.join(",") === "3STAR:false,Cola:true,(blank):false", `the popover reopens with ${state.join(", ")}`);
        click(byTestId("canvas-filter-cancel", root())!);
        await verified(s, abs2(), "after the variants filter");
      },
    );
  },
};

export default scenario;
