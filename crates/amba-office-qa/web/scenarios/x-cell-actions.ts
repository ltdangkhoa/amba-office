/**
 * The cell menu's Cut, Clear contents, Format ▸, Comment and Link against the
 * real app on the synthetic `sort-filter-xlsx` (sheet "BCTC": codes 110, 120, 130, 310, 410 in
 * A2:A6, numbers in D2:D6). A person drives the grid with the right-click menu and ⌘K; every
 * check on a write reads the file on disk (the host's tile, the zip parts, the Office verifier).
 * The paste is the native `paste` event the grid listens to, carrying the copy's text.
 */
import { byTestId, click, frames, press, sleep, typeInto, waitFor } from "../dom";
import { menuItem } from "../cellMenu";
import { officeVerify, openFromTree, projectWith, zipNames, zipPart } from "../files";
import { cellPoint, clickCell, dragCells, displayed, engineFormat, grid, gridKey, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";

const FILE = "desk/BCTC.xlsx";
const SHEET = "BCTC";

const root = () => viewerRoot() as HTMLElement;

async function verified(s: StepContext, abs: string, what: string) {
  const v = await officeVerify(abs);
  s.check(v.problems.length === 0, `${what}: the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
}

/** Right-clicks cell (row, col) and runs the host menu's item `id`. */
async function menuOn(row: number, col: number, id: string) {
  await clickCell(row, col);
  const p = cellPoint(row, col);
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 2, buttons: 2 }));
  const item = await menuItem(id);
  if (item.hasAttribute("disabled")) throw new Error(`the menu item ${id} is disabled`);
  click(item);
  await frames(2);
}

/** Runs the menu item `id` on the current selection (right-click inside it). */
async function menuOnSelection(row: number, col: number, id: string) {
  const p = cellPoint(row, col);
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 2, buttons: 2 }));
  click(await menuItem(id));
  await frames(2);
}

/** ⌘V with `text` on the clipboard: the native `paste` event the grid listens to. */
function pasteText(text: string) {
  const g = grid();
  g.el.focus({ preventScroll: true });
  const data = new DataTransfer();
  data.setData("text/plain", text);
  g.el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
}

const ants = () => byTestId("canvas-cut-ants", root());
const text = async (f: SheetFile, r: number, c: number) => (await displayed(f, r, c, 1, 1)).get(`${String.fromCharCode(65 + c)}${r + 1}`)?.text ?? "";

const scenario: Scenario = {
  ref: "x-cell-actions",
  title: "Cell menu: Cut, Clear contents, Format ▸, Comment, Link (⌘K)",
  async run(h: Harness) {
    const p = await projectWith(h, "Cell actions QA", [["sort-filter-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: SHEET };

    const cut = await h.step(
      "x-cell-actions-1",
      "Cắt ô A2, dán vào G8, hoàn tác",
      "Mở BCTC.xlsx, chuột phải vào A2 (110) và chọn Cắt: ô có viền kiến chạy; Esc bỏ viền. Cắt lại, chọn G8 và dán: G8 là 110, A2 trống, viền mất; ⌘Z đưa 110 về A2 và G8 trống; file hợp lệ.",
      async (s) => {
        await openFromTree(FILE);
        await waitFor(() => byTestId("canvas-sheet-viewer"), "the viewer", 20_000);
        await waitFor(() => version(), "the sheet layout", 20_000);
        s.check((await text(f, 1, 0)) === "110", "A2 starts as 110");
        await menuOn(1, 0, "cut");
        await waitFor(() => ants(), "the marching ants", 3000);
        s.check(!!ants(), "the cut cell has the marching ants");
        await gridKey("Escape");
        s.check(!ants(), "Esc cancels the cut");
        await menuOn(1, 0, "cut");
        await waitFor(() => ants(), "the marching ants again", 3000);
        await clickCell(7, 6);
        const prev = version();
        pasteText("110");
        await settle(prev, "the paste of the cut");
        s.check((await text(f, 7, 6)) === "110", `G8 reads ${await text(f, 7, 6)}`);
        s.check((await text(f, 1, 0)) === "", `A2 is empty (${JSON.stringify(await text(f, 1, 0))})`);
        s.check((await text(f, 2, 0)) === "120", "A3 stays 120");
        s.check(!ants(), "the ants are gone after the paste");
        await verified(s, abs, "after the cut");
        const before = version();
        await gridKey("z", { meta: true });
        await settle(before, "the undo");
        s.check((await text(f, 1, 0)) === "110", "⌘Z puts 110 back in A2");
        s.check((await text(f, 7, 6)) === "", "⌘Z empties G8");
      },
    );
    if (!cut) {
      for (const id of ["x-cell-actions-2", "x-cell-actions-3", "x-cell-actions-4", "x-cell-actions-5"]) h.skip(id, id, "", "skipped: step x-cell-actions-1 failed");
      return;
    }

    await h.step(
      "x-cell-actions-2",
      "Xóa nội dung A2:A3, hoàn tác",
      "Chọn A2:A3 và chuột phải > Xóa nội dung: hai ô trống, A4 vẫn 130; ⌘Z trả lại 110 và 120.",
      async (s) => {
        await dragCells(1, 0, 2, 0);
        const prev = version();
        await menuOnSelection(1, 0, "clear-contents");
        await settle(prev, "the clear");
        s.check((await text(f, 1, 0)) === "" && (await text(f, 2, 0)) === "", "A2 and A3 are empty");
        s.check((await text(f, 3, 0)) === "130", "A4 stays 130");
        const before = version();
        await gridKey("z", { meta: true });
        await settle(before, "the undo");
        s.check((await text(f, 1, 0)) === "110" && (await text(f, 2, 0)) === "120", "⌘Z brings 110 and 120 back");
        await verified(s, abs, "after the clear and undo");
      },
    );

    await h.step(
      "x-cell-actions-3",
      "Định dạng > Phần trăm",
      "Chuột phải vào D3, Định dạng > Định dạng số > Phần trăm: định dạng số của D3 trong file là phần trăm.",
      async (s) => {
        const prev = version();
        // Format ▸ Number format ▸ Percent: each level is opened with a click, as a person would.
        await clickCell(2, 3);
        const at = cellPoint(2, 3);
        grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: at.x, clientY: at.y, button: 2, buttons: 2 }));
        click(await menuItem("format-menu"));
        click(await menuItem("number-menu"));
        click(await menuItem("fmt-percent"));
        await frames(2);
        await settle(prev, "the number format");
        const fmt = await engineFormat(f, 2, 3);
        s.check(fmt.numberKind === "percent", `D3 reads as ${fmt.numberKind} (${fmt.numFormat})`);
        await verified(s, abs, "after the format");
      },
    );

    await h.step(
      "x-cell-actions-4",
      "Thêm bình luận vào A4",
      "Chuột phải vào A4 > Bình luận, gõ một ghi chú và Lưu: ô có góc đỏ, file có phần comments chứa ghi chú, file hợp lệ.",
      async (s) => {
        await menuOn(3, 0, "comment");
        const box = await waitFor(() => byTestId("canvas-note-dialog", root()), "the comment box", 3000);
        s.check(box.dataset.kind === "comment", "the comment box is open");
        typeInto(byTestId("canvas-note-text", root()) as HTMLInputElement, "Kiểm tra với ngân hàng");
        const prev = version();
        click(byTestId("canvas-note-save", root())!);
        await settle(prev, "the comment");
        const names = await zipNames(abs);
        s.check(names.some((n) => /^xl\/comments\d*\.xml$/.test(n)), `the file has a comments part (${names.filter((n) => /comments|vml/i.test(n)).join(", ")})`);
        const comments = (await zipPart(abs, names.find((n) => /^xl\/comments\d*\.xml$/.test(n)) ?? "")) ?? "";
        s.check(comments.includes("Kiểm tra với ngân hàng") && /ref="A4"/.test(comments), "the part holds the note on A4");
        await waitFor(() => byTestId("canvas-note-corner", root()), "the red corner", 5000);
        s.check(!!byTestId("canvas-note-corner", root()), "the cell has a red corner");
        await verified(s, abs, "after the comment");
        await s.shot("comment");
      },
    );

    await h.step(
      "x-cell-actions-5",
      "Thêm liên kết vào A5 bằng ⌘K",
      "Chọn A5, bấm ⌘K, gõ https://example.com và Lưu: file có phần hyperlinks trỏ vào A5 và một quan hệ ngoài tới địa chỉ đó; file hợp lệ.",
      async (s) => {
        await clickCell(4, 0);
        await gridKey("k", { meta: true });
        const box = await waitFor(() => byTestId("canvas-note-dialog", root()), "the link box", 3000);
        s.check(box.dataset.kind === "link", "⌘K opens the link box");
        typeInto(byTestId("canvas-link-address", root()) as HTMLInputElement, "https://example.com");
        const prev = version();
        press("Enter", {}, byTestId("canvas-link-address", root())!);
        await settle(prev, "the link");
        await sleep(100);
        const sheet = (await zipPart(abs, "xl/worksheets/sheet1.xml")) ?? "";
        s.check(/<hyperlinks>[\s\S]*ref="A5"/.test(sheet), "the sheet has a hyperlink on A5");
        const rels = (await zipPart(abs, "xl/worksheets/_rels/sheet1.xml.rels")) ?? "";
        s.check(rels.includes("https://example.com") && rels.includes("TargetMode=\"External\""), "an external relationship holds the address");
        await verified(s, abs, "after the link");
      },
    );
  },
};

export default scenario;
