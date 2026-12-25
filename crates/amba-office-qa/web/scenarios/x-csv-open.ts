/**
 * Delimited files in the canvas grid: the same 12,000 made-up invoices as a comma `.csv` (UTF-8),
 * a semicolon `.csv` (UTF-8 with a BOM, CRLF) and a `.tsv` (`fixture_csv.rs`). Each opens from the
 * tree with its delimiter found, the grid paints the right cells (Vietnamese text, a quoted field
 * with the delimiter in it, a line break in a cell, leading zeros kept), a far row and the last row
 * paint after scrolling, the find bar goes to the only match, and the file's bytes stay the same.
 */
import { byTestId, frames, press, testId, typeInto, waitFor } from "../dom";
import { closeFile, fileBytes, openFromTree, projectWith, sameBytes } from "../files";
import { clickCell, displayed, grid, viewerRoot } from "../grid";
import type { Harness } from "../harness";
import type { Scenario } from "../scenario";

const SHEET = "Sheet 1";
/** 0-based last row: a header and 12,000 data rows. */
const LAST = 12_000;
/** The only row with `FAR_TEXT` (0-based), in column B. */
const FAR_ROW = 9_000;
const FAR_TEXT = "Chi nhánh Đà Nẵng";

// `treeRow` finds a file by a part of its name, so no name here may be the end of another.
const FILES = [
  { id: "comma", kind: "csv-comma", rel: "desk/DauPhay.csv", delim: ",", label: "dấu phẩy" },
  { id: "semicolon", kind: "csv-semicolon", rel: "desk/ChamPhay.csv", delim: ";", label: "dấu chấm phẩy" },
  { id: "tab", kind: "csv-tab", rel: "desk/Tab.tsv", delim: "\t", label: "tab" },
] as const;

const painted = (row: number, col: number) => grid().cellAt?.(row, col)?.cell.text ?? null;
const findPart = (id: string) => byTestId(id, viewerRoot());
const count = () => findPart("canvas-find-count")?.textContent?.trim() ?? "";

const scenario: Scenario = {
  ref: "x-csv-open",
  title: "CSV and TSV: right cells, far rows, find, file unchanged",
  async run(h: Harness) {
    const p = await projectWith(
      h,
      "Csv QA",
      FILES.map((f): [string, string] => [f.kind, f.rel]),
    );
    for (const f of FILES) {
      const name = f.rel.split("/")[1];
      const before = await fileBytes(p.abs(f.rel));
      const id = (n: number) => `csv-${f.id}-${n}`;

      const opened = await h.step(id(1), `Mở ${name} (${f.label}): đúng cột, đúng chữ Việt`, `Bấm ${name} trong cây file: lưới có 4 cột và ${LAST + 1} hàng; A1 "Mã", D1 "Ghi chú"; B2 có cả ${f.label} và dấu ngoặc kép trong ô; D3 có hai dòng; A4 là 007.`, async (s) => {
        await openFromTree(f.rel);
        // The tab opened before stays mounted: wait for the grid of this file (its B2 differs).
        const b2 = `Nguyễn Thị Ánh${f.delim} "Đại Phát"`;
        await waitFor(() => (grid().geometry.value?.lastRow === LAST && painted(1, 1) === b2 ? true : null), `${name} painted with B2 = ${b2}`, 30_000);
        const geo = grid().geometry.value;
        s.check(geo?.lastRow === LAST && geo.lastCol === 3, `${(geo?.lastRow ?? -1) + 1} rows, ${(geo?.lastCol ?? -1) + 1} columns`);
        for (const [row, col, want] of [
          [0, 0, "Mã"],
          [0, 1, "Khách hàng"],
          [0, 3, "Ghi chú"],
          [1, 2, "1000"],
          [2, 1, "Trần Văn Đức"],
          [2, 3, "dòng một\ndòng hai"],
          [3, 0, "007"],
          [3, 1, "Lê Thị Hường"],
        ] as const) {
          s.check(painted(row, col) === want, `row ${row + 1}, column ${col + 1} paints ${JSON.stringify(painted(row, col))}`);
        }
        const host = await displayed({ projectId: p.project.id, path: f.rel, sheet: SHEET }, 0, 0, 4, 4);
        s.check(host.get("B2")?.text === b2, `the host serves B2 = ${host.get("B2")?.text}`);
        await s.shot(f.id);
      });
      if (!opened) {
        for (const n of [2, 3, 4]) h.skip(id(n), "", "", `skipped: ${id(1)} failed`);
        continue;
      }

      await h.step(id(2), `${name}: cuộn tới hàng xa và hàng cuối`, `Cuộn tới hàng ${FAR_ROW + 1} rồi hàng ${LAST + 1}: các ô ở đó hiện đúng chữ.`, async (s) => {
        const g = grid();
        for (const [row, col, want] of [
          [FAR_ROW, 1, FAR_TEXT],
          [LAST, 0, "HD-12000"],
        ] as const) {
          g.scrollTo?.(0, g.geometry.value!.rows.offset(Math.max(0, row - 5)));
          const text = await waitFor(() => painted(row, col), `row ${row + 1} painted`, 30_000);
          s.check(text === want, `row ${row + 1} paints ${text}`);
        }
        await s.shot(`${f.id}-end`);
        g.scrollTo?.(0, 0);
        await frames(2);
      });

      await h.step(id(3), `${name}: tìm "đà nẵng"`, `Ctrl+F, gõ "đà nẵng": đếm 1; Enter tới B${FAR_ROW + 1}. Gõ chữ không có: không đếm được ô nào.`, async (s) => {
        await clickCell(0, 0);
        press("f", { ctrl: true }, grid().el);
        const box = (await testId("canvas-find", viewerRoot(), 5000)) as HTMLInputElement;
        typeInto(box, "đà nẵng");
        await waitFor(() => /\/1$/.test(count()) || null, "one match", 30_000);
        press("Enter", {}, box);
        await waitFor(() => (grid().active.value.row === FAR_ROW && grid().active.value.col === 1 ? true : null), `B${FAR_ROW + 1}`, 10_000);
        s.check(count() === "1/1", `Enter → B${FAR_ROW + 1} (${count()})`);
        typeInto(box, "không có chữ này");
        await waitFor(() => !/\/1$/.test(count()) || null, "the count to change", 30_000);
        s.check(!/[1-9]/.test(count()), `no match reads "${count()}"`);
        press("Escape", {}, box);
        await waitFor(() => !findPart("canvas-findbar") || null, "the find bar to close", 3000);
      });

      await h.step(id(4), `${name}: file không đổi`, `Đóng ${name}: từng byte của file vẫn như trước khi mở.`, async (s) => {
        await closeFile(f.rel);
        s.check(sameBytes(before, await fileBytes(p.abs(f.rel))), `${name} is byte-identical (${before.length} bytes)`);
      });
    }
  },
};

export default scenario;
