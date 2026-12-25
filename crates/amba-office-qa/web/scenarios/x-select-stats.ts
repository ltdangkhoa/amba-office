/**
 * Several ranges, the selection stats bar and the date menu, against the real app on the
 * synthetic BCTC workbook (`bctc-xlsx`, sheet `CĐKT`: header row 1, items 2-7, amounts in C and
 * D, total row 8). A person ⌘-clicks separate cells and ⇧-extends a range, reads Sum / Average /
 * Count / Min / Max, bolds every range in one write (one ⌘Z gives the bytes back), then types two
 * dates and picks `dd/mm/yyyy` and `dddd, d mmmm yyyy` from the date menu; the file on disk
 * carries both codes and passes the Office verifier.
 */
import { byTestId, click, clickAt, frames, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes } from "../files";
import { a1, bar, cellPoint, clickCell, control, displayed, engineFormat, grid, gridKey, settle, version, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";
import { invoke } from "@tauri-apps/api/core";

const FILE = "desk/BCTC.xlsx";
const SHEET = "CĐKT";
type Rect = { firstRow: number; firstCol: number; lastRow: number; lastCol: number };

const ranges = () => (grid() as unknown as { ranges: { value: Rect[] } }).ranges.value;
const digits = (t: string) => (/^\s*[-\u2212]/.test(t) ? "-" : "") + t.replace(/[^\d]/g, "");
const statOf = (k: string) => byTestId("sheet-stats")?.querySelector<HTMLElement>(`[data-stat="${k}"] .sel-stat-value`)?.textContent?.trim() ?? null;

async function cmdClick(row: number, col: number) {
  const p = cellPoint(row, col);
  clickAt(p.x, p.y, { meta: true }, grid().el);
  await frames(2);
}

async function wrote(what: string, act: () => Promise<void> | void) {
  const prev = version();
  await act();
  await settle(prev, what);
}

async function typeIn(row: number, col: number, text: string) {
  await clickCell(row, col);
  const prev = version();
  press("x", {}, grid().el);
  const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
  ed.value = text;
  ed.dispatchEvent(new Event("input", { bubbles: true }));
  await sleep(100);
  press("Enter", {}, ed);
  await settle(prev, `typing ${text}`);
}

async function pickDate(code: string) {
  click(await control("date"));
  const item = await waitFor(() => Array.from(bar().querySelectorAll<HTMLElement>('[data-testid^="fb-date-"]')).find((e) => e.dataset.testid === `fb-date-code:${code}`) ?? null, `the date entry ${code}`, 3000);
  click(item);
  await frames(2);
}

const scenario: Scenario = {
  ref: "x-select-stats",
  title: "Several ranges with ⌘-click, the selection stats bar, date formats from the date menu",
  async run(h: Harness) {
    const p = await projectWith(h, "Select stats QA", [["bctc-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: SHEET };
    const picked = [[1, 2], [2, 3], [4, 2], [6, 3], [7, 3]] as const;

    const opened = await h.step("x-select-stats-1", "⌘-click ba ô rời và một vùng: thanh số liệu đúng", "Mở BCTC.xlsx, bấm C2, ⌘-click D3 và C5, ⌘-click D7 rồi ⇧-click D8: bốn vùng được vẽ; thanh dưới lưới hiện Tổng, Trung bình, Đếm, Nhỏ nhất, Lớn nhất đúng với các ô đó.", async (s: StepContext) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 20_000);
      await sleep(300);
      await clickCell(1, 2);
      await cmdClick(2, 3);
      await cmdClick(4, 2);
      await cmdClick(6, 3);
      clickAt(cellPoint(7, 3).x, cellPoint(7, 3).y, { shift: true }, grid().el);
      await frames(2);
      const rs = ranges();
      s.check(rs.length === 4, `four ranges selected (${JSON.stringify(rs)})`);
      s.check(document.querySelectorAll(".sel-range").length >= 4, "every range is drawn");
      const cells = await displayed(f, 0, 0, 10, 6);
      const nums = picked.map(([r, c]) => cells.get(a1(r, c))?.value).filter((v): v is { kind: "number"; value: number } => v?.kind === "number").map((v) => v.value);
      const count = picked.filter(([r, c]) => (cells.get(a1(r, c))?.value.kind ?? "empty") !== "empty").length;
      const sum = nums.reduce((a, b) => a + b, 0);
      await waitFor(() => statOf("sum"), "the stats bar", 5000);
      await sleep(400);
      s.note(`numbers ${nums.join(", ")}; bar: ${byTestId("sheet-stats")?.textContent?.replace(/\s+/g, " ").trim()}`);
      s.check(statOf("count") === String(count), `Đếm ${statOf("count")} = ${count}`);
      s.check(digits(statOf("sum") ?? "").startsWith(String(Math.trunc(sum))), `Tổng ${statOf("sum")} ≈ ${sum}`);
      s.check(digits(statOf("min") ?? "").startsWith(String(Math.trunc(Math.min(...nums)))), `Nhỏ nhất ${statOf("min")}`);
      s.check(digits(statOf("max") ?? "").startsWith(String(Math.trunc(Math.max(...nums)))), `Lớn nhất ${statOf("max")}`);
      s.check(digits(statOf("average") ?? "").startsWith(String(Math.trunc(sum / nums.length))), `Trung bình ${statOf("average")}`);
      s.check(!/≈/.test(byTestId("sheet-stats")?.textContent ?? ""), "the stats are exact (no ≈)");
      await s.shot("stats");
    });
    if (!opened) {
      for (const id of ["x-select-stats-2", "x-select-stats-3"]) h.skip(id, id, "", "skipped: step x-select-stats-1 failed");
      return;
    }

    await h.step("x-select-stats-2", "⌘B tô đậm mọi vùng, một ⌘Z trả lại", "Với bốn vùng đang chọn, bấm ⌘B: C2, D3, C5, D7 và D8 đều đậm trong file; một lần ⌘Z trả file về từng byte.", async (s) => {
      const before = await fileBytes(abs);
      await wrote("bold", () => gridKey("b", { meta: true }));
      for (const [r, c] of picked) s.check((await engineFormat(f, r, c)).bold, `${a1(r, c)} is bold`);
      s.check(!(await engineFormat(f, 2, 2)).bold, "C3 (not selected) stays as it was");
      await wrote("undo", () => gridKey("z", { meta: true }));
      s.check(sameBytes(before, await fileBytes(abs)), "one ⌘Z gives back the file byte for byte");
    });

    await h.step("x-select-stats-3", "Menu ngày: dd/mm/yyyy và dddd, d mmmm yyyy", "Gõ 2026-03-05 vào F2 và F3; chọn F2, menu Ngày giờ → 05/03/2026; chọn F3 → Thursday, 5 March 2026. File lưu đúng hai mã numFmt và qua bộ kiểm tra Office.", async (s) => {
      await typeIn(1, 5, "2026-03-05");
      await typeIn(2, 5, "2026-03-05");
      await clickCell(1, 5);
      await wrote("dd/mm/yyyy", () => pickDate("dd/mm/yyyy"));
      await clickCell(2, 5);
      await wrote("long date", () => pickDate("dddd, d mmmm yyyy"));
      const t = await displayed(f, 1, 5, 2, 1);
      s.check(t.get("F2")?.text === "05/03/2026", `F2 shows ${t.get("F2")?.text}`);
      s.check(t.get("F3")?.text === "Thursday, 5 March 2026", `F3 shows ${t.get("F3")?.text}`);
      const check = await invoke<{ problems: string[]; cells: Array<{ format: { numFormat: string } | null }> }>("qa_office_check", {
        path: abs,
        cells: [{ sheet: SHEET, row: 1, col: 5 }, { sheet: SHEET, row: 2, col: 5 }],
      });
      s.check(check.problems.length === 0, `the Office verifier finds no problem${check.problems.length ? ` (${check.problems.join("; ")})` : ""}`);
      const codes = check.cells.map((c) => c.format?.numFormat);
      s.check(codes[0] === "dd/mm/yyyy" && codes[1] === "dddd, d mmmm yyyy", `the file stores ${JSON.stringify(codes)}`);
      await s.shot("dates");
    });
  },
};

export default scenario;
