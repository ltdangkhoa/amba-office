/**
 * A binary `.xlsb` with a hyperlink, a note, a conditional format and an autofilter, edited and
 * saved back as `.xlsb`. The synthetic `xlsb-rich` book: `Chi tiết` has a filter on A1:C4, a format
 * on A1:B4 and a link on C1 to https://example.org/; `Doanh thu` has a note on A1. A row is
 * inserted above the filter and column B deleted (the link, filter and format follow; the binary
 * save gate checks their ranges); on `Doanh thu` a note is added on D7 and edited, the note on A1
 * deleted and a row inserted above D7 (the note follows to D8); a link is added with ⌘K and
 * edited, and two cells are merged on the filtered sheet. After every step the file is still an
 * `.xlsb`; reopening shows each edit; two independent readers see a temporary copy the same way;
 * ⌘Z restores the original bytes. `Doanh thu` also has a picture on D2:G5, a chart on D7:G12 over
 * B2:B4 and a table on A1:B4; a row inserted above row 2 moves the picture and the chart, and the
 * chart's series and the table follow (the binary save gate checks the table range).
 */
import { invoke } from "@tauri-apps/api/core";
import { menuItem } from "../cellMenu";
import { byTestId, click, frames, press, sleep, typeInto, waitFor } from "../dom";
import { fileBytes, projectWith, sameBytes, zipPart } from "../files";
import { cellPoint, clickCell, dragCells, engineFormat, grid, gridKey, pressControl, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import { openXls } from "../xls";
import type { Scenario } from "../scenario";

const FILE = "desk/Rich.xlsb";
const S1 = "Doanh thu";
const S2 = "Chi tiết";

type Notes = Awaited<ReturnType<ReturnType<typeof host>["notes"]>>;
type Link = Notes["links"][number];

const root = () => viewerRoot() as HTMLElement;
const tabOf = (name: string) =>
  Array.from(root().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]')).find((t) => t.dataset.sheet === name) ?? null;

/** An .xlsb package: a zip holding `xl/workbook.bin`. */
function isXlsb(b: Uint8Array): boolean {
  if (b[0] !== 0x50 || b[1] !== 0x4b) return false;
  const name = new TextEncoder().encode("xl/workbook.bin");
  outer: for (let i = 0; i + name.length <= b.length; i++) {
    for (let j = 0; j < name.length; j++) if (b[i + j] !== name[j]) continue outer;
    return true;
  }
  return false;
}

/** Right-clicks a cell, runs the grid menu's `id` and confirms the "whole row/column?" dialog. */
async function cellMenu(row: number, col: number, id: string) {
  await clickCell(row, col);
  const pt = cellPoint(row, col);
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: pt.x, clientY: pt.y, button: 2, buttons: 2 }));
  click(await menuItem(id));
  await frames(2);
  const ok = await waitFor(() => byTestId("canvas-structure-ok"), "the structure dialog", 3000).catch(() => null);
  if (ok) click(ok);
}

/** Right-clicks a cell, opens its note box and saves `text`, or deletes the note when `null`. */
async function noteWith(row: number, col: number, text: string | null) {
  await clickCell(row, col);
  const pt = cellPoint(row, col);
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: pt.x, clientY: pt.y, button: 2, buttons: 2 }));
  click(await menuItem("comment"));
  const box = await waitFor(() => byTestId("canvas-note-dialog", root()), "the note box", 3000);
  if (box.dataset.kind !== "comment") throw new Error("the menu did not open the note box");
  if (text === null) {
    click(await waitFor(() => byTestId("canvas-note-delete", root()), "the note's delete button", 5000));
    return;
  }
  typeInto(byTestId("canvas-note-text", root()) as HTMLInputElement, text);
  click(byTestId("canvas-note-save", root())!);
}

const noteText = (n: Notes) => n.comments.map((c) => `${c.row},${c.col}:${c.text}`).sort().join(" | ");

/** Selects a cell, opens the ⌘K link box and saves `url`. */
async function linkWith(row: number, col: number, url: string) {
  await clickCell(row, col);
  await gridKey("k", { meta: true });
  const box = await waitFor(() => byTestId("canvas-note-dialog", root()), "the link box", 3000);
  if (box.dataset.kind !== "link") throw new Error("⌘K did not open the link box");
  const input = byTestId("canvas-link-address", root()) as HTMLInputElement;
  typeInto(input, url);
  press("Enter", {}, input);
}

const linkText = (ls: Link[]) => ls.map((l) => `${l.row},${l.col}→${l.url ?? l.location}`).sort().join(" | ");

/** The step of the readers as the report shows it; an app may name its own. */
const READERS = {
  short: "Hai bộ đọc độc lập đọc cùng giá trị",
  text: "Đọc bản sao tạm của file bằng calamine và bộ chuyển đổi của app: cả hai thấy Chi tiết!A2 = 7 và Doanh thu!B6 = 1697.25.",
};

export const xlsbRich = ({ readers = READERS }: { readers?: typeof READERS } = {}): Scenario => ({
  ref: "x-xlsb-rich",
  title: "Binary .xlsb with a link, a note, a format and a filter: rows and columns move them, notes and links are added, edited and deleted, cells merge; saved as .xlsb; readers agree; ⌘Z restores the bytes",
  async run(h: Harness) {
    const p = await projectWith(h, "Xlsb rich QA", [["xlsb-rich", FILE]]);
    const abs = p.abs(FILE);
    const shots: Uint8Array[] = [];
    const on = (sheet: string): SheetFile => ({ projectId: p.project.id, path: FILE, sheet });
    const notes = (sheet: string) => host().notes(on(sheet));

    /** One write: the file changed, is still an .xlsb, and is kept for the undo checks. */
    async function wrote(s: StepContext, what: string, act: () => Promise<void>) {
      const prev = version();
      await act();
      await settle(prev, what);
      const now = await fileBytes(abs);
      s.check(isXlsb(now), `${what}: the file on disk is still an .xlsb`);
      s.check(!sameBytes(shots[shots.length - 1], now), `${what}: the file bytes changed`);
      shots.push(now);
    }

    await h.step("x-xlsb-rich-1", "Mở Rich.xlsb, sang tab Chi tiết", "Bấm Rich.xlsb trong cây file, rồi tab Chi tiết: C1 có liên kết tới https://example.org/; Doanh thu!A1 có ghi chú.", async (s) => {
      await openXls(FILE, S1);
      shots.push(await fileBytes(abs));
      s.check(isXlsb(shots[0]), "the file starts as an .xlsb");
      const n1 = await notes(S1);
      s.check(n1.comments.some((c) => c.row === 0 && c.col === 0), `notes of ${S1}: ${JSON.stringify(n1.comments)}`);
      click(tabOf(S2)!);
      await frames(4);
      const links = (await notes(S2)).links;
      s.check(linkText(links) === "0,2→https://example.org/", `links ${linkText(links)}`);
    });

    await h.step("x-xlsb-rich-2", "Chèn dòng phía trên vùng lọc", "Chuột phải ô A1, Chèn dòng phía trên: liên kết chuyển xuống C2; vùng lọc A2:C5 và định dạng A2:B5 đi theo (bộ kiểm tra lưu .xlsb đối chiếu); file vẫn là .xlsb.", async (s) => {
      await wrote(s, "insert row", () => cellMenu(0, 0, "insert-rows-above"));
      const links = (await notes(S2)).links;
      s.check(linkText(links) === "1,2→https://example.org/", `links ${linkText(links)}`);
    });

    await h.step("x-xlsb-rich-3", "Xoá cột B", "Chuột phải ô B2, Xoá cột: liên kết thành B2; vùng lọc A2:B5 và định dạng A2:A5 đi theo; file vẫn là .xlsb.", async (s) => {
      await wrote(s, "delete column", () => cellMenu(1, 1, "delete-cols"));
      const links = (await notes(S2)).links;
      s.check(linkText(links) === "1,1→https://example.org/", `links ${linkText(links)}`);
    });

    await h.step("x-xlsb-rich-4", "Thêm, sửa, xoá ghi chú; chèn dòng phía trên ghi chú", "Sang tab Doanh thu. Chuột phải D7 > Bình luận, gõ Cần đối chiếu, Lưu; mở lại, sửa thành Đã đối chiếu, Lưu; chuột phải A1 > Bình luận > Xoá; chuột phải D7, Chèn dòng phía trên: ghi chú chuyển xuống D8. Sau mỗi bước file vẫn là .xlsb.", async (s) => {
      click(tabOf(S1)!);
      await frames(4);
      await wrote(s, "add note", () => noteWith(6, 3, "Cần đối chiếu"));
      s.check(noteText(await notes(S1)) === "0,0:Số liệu tạm | 6,3:Cần đối chiếu", `notes ${noteText(await notes(S1))}`);
      await wrote(s, "edit note", () => noteWith(6, 3, "Đã đối chiếu"));
      s.check(noteText(await notes(S1)) === "0,0:Số liệu tạm | 6,3:Đã đối chiếu", `notes ${noteText(await notes(S1))}`);
      await wrote(s, "delete note", () => noteWith(0, 0, null));
      s.check(noteText(await notes(S1)) === "6,3:Đã đối chiếu", `notes ${noteText(await notes(S1))}`);
      await wrote(s, "insert row above the note", () => cellMenu(6, 3, "insert-rows-above"));
      s.check(noteText(await notes(S1)) === "7,3:Đã đối chiếu", `notes ${noteText(await notes(S1))}`);
      click(tabOf(S2)!);
      await frames(4);
    });

    await h.step("x-xlsb-rich-5", "Thêm liên kết A6 bằng ⌘K rồi sửa nó", "Chọn A6, ⌘K, gõ https://example.com/a, Enter; rồi ⌘K lần nữa, gõ https://example.com/b, Enter: A6 trỏ tới /b; file vẫn là .xlsb.", async (s) => {
      await wrote(s, "add link", () => linkWith(5, 0, "https://example.com/a"));
      let links = (await notes(S2)).links;
      s.check(linkText(links) === "1,1→https://example.org/ | 5,0→https://example.com/a", `links ${linkText(links)}`);
      await wrote(s, "edit link", () => linkWith(5, 0, "https://example.com/b"));
      links = (await notes(S2)).links;
      s.check(linkText(links) === "1,1→https://example.org/ | 5,0→https://example.com/b", `links ${linkText(links)}`);
    });

    await h.step("x-xlsb-rich-6", "Gộp ô A7:B7 trên sheet có lọc", "Chọn A7:B7, bấm Gộp ô: hai ô gộp lại và file lưu lại dạng .xlsb.", async (s) => {
      await wrote(s, "merge", async () => {
        await dragCells(6, 0, 6, 1);
        await pressControl("merge");
      });
      s.check(!!(await engineFormat(on(S2), 6, 0)).merged, "A7 is merged");
    });

    await h.step("x-xlsb-rich-10", "Chèn dòng trên sheet có ảnh, biểu đồ, bảng", "Sang tab Doanh thu, chuột phải A2, Chèn dòng phía trên: ảnh thành D3:G6, biểu đồ D9:G14 (đã dời ở bước 4) với chuỗi B3:B5, bảng A1:B5; file vẫn là .xlsb.", async (s) => {
      click(tabOf(S1)!);
      await frames(4);
      await wrote(s, "insert row above pictures", () => cellMenu(1, 0, "insert-rows-above"));
      const drawing = (await zipPart(abs, "xl/drawings/drawing1.xml")) ?? "";
      const rows = Array.from(drawing.matchAll(/<xdr:row>(\d+)<\/xdr:row>/g)).map((m) => m[1]).join(",");
      s.check(rows === "2,5,8,13", `anchor rows ${rows}`);
      s.check(drawing.includes("<xdr:rowOff>25400</xdr:rowOff>"), "the anchor offsets are kept");
      const chart = (await zipPart(abs, "xl/charts/chart1.xml")) ?? "";
      s.check(chart.includes("<c:f>'Doanh thu'!$B$3:$B$5</c:f>"), `chart series ${chart.match(/<c:f>[^<]*/)?.[0]}`);
      s.check((await zipPart(abs, "xl/worksheets/_rels/sheet1.bin.rels"))?.includes("tables/table1.bin") === true, "the table is still related");
    });

    await h.step("x-xlsb-rich-7", "Mở lại: mọi thay đổi còn đó", "Mở lại Rich.xlsb: tab Chi tiết có liên kết B2 và A6 (/b), A7:B7 gộp; Doanh thu chỉ còn ghi chú D9 (Đã đối chiếu) sau dòng chèn ở bước 10.", async (s) => {
      await openXls(FILE, S1);
      click(tabOf(S2)!);
      await frames(4);
      await sleep(200);
      const links = (await notes(S2)).links;
      s.check(linkText(links) === "1,1→https://example.org/ | 5,0→https://example.com/b", `links ${linkText(links)}`);
      s.check(!!(await engineFormat(on(S2), 6, 0)).merged, "A7 is still merged");
      s.check(noteText(await notes(S1)) === "8,3:Đã đối chiếu", `notes of ${S1}: ${noteText(await notes(S1))}`);
      await s.shot("reopened");
    });

    await h.step("x-xlsb-rich-8", readers.short, readers.text, async (s) => {
      const want: Record<string, string> = { [`${S2}!A2`]: "7", [`${S1}!B6`]: "1697.25" };
      const r = await invoke<{ calamine: Record<string, string>; converted?: Record<string, string> | null; convertedSkip?: string | null }>("qa_xlsb_readers", { path: abs, cells: Object.keys(want) });
      s.check(Object.entries(want).every(([c, v]) => r.calamine[c] === v), `calamine: ${JSON.stringify(r.calamine)}`);
      if (r.converted) s.check(Object.entries(want).every(([c, v]) => r.converted![c] === v), `converted copy: ${JSON.stringify(r.converted)}`);
      else s.check(false, `the converter did not run: ${r.convertedSkip}`);
    });

    await h.step("x-xlsb-rich-9", "⌘Z từng bước: file về đúng từng byte", "Bấm ⌘Z một lần cho mỗi thay đổi: sau mỗi lần file có đúng byte của trạng thái trước đó; lần cuối bằng file gốc.", async (s) => {
      for (let i = shots.length - 1; i >= 1; i--) {
        const prev = version();
        await gridKey("z", { meta: true });
        await settle(prev, `undo ${shots.length - i}`);
        s.check(sameBytes(shots[i - 1], await fileBytes(abs)), `after undo ${shots.length - i} the file equals the state ${i - 1}`);
      }
      s.check(sameBytes(shots[0], await fileBytes(abs)), "the file equals the original byte for byte");
      await s.shot("undone");
    });
  },
});

export default xlsbRich();
