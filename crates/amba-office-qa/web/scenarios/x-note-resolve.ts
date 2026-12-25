/**
 * A cell note is resolved and reopened in the note box, on the synthetic `grid-xlsx` (sheet
 * "Grid"). A note is written on B2 (Comment item), opened again, and Resolve pressed: the corner
 * turns muted grey, the popover shows "Resolved" with the thread collapsed, and the file holds a
 * threaded comment with `done="1"` that passes the office verifier. Reopening the file keeps it
 * resolved; Reopen brings the red corner back and the file loses `done`, which also survives
 * reopening. In a binary `.xlsb` (synthetic `xlsb-rich`, note on Doanh thu!A1) the Resolve button
 * is on too (the full flow is x-xlsb-note-reply).
 */
import { byTestId, click, frames, sleep, testId, typeInto, waitFor } from "../dom";
import { menuItem } from "../cellMenu";
import { officeVerify, openFromTree, projectWith, zipNames, zipPart } from "../files";
import { cellPoint, clickCell, grid, settle, version, viewerRoot } from "../grid";
import type { Harness } from "../harness";
import { host } from "../host";
import { openXls } from "../xls";
import type { Scenario } from "../scenario";

const XLSX = "desk/Grid.xlsx";
const OTHER = "desk/Other.xlsx";
const XLSB = "desk/Rich.xlsb";
const SHEET = "Grid";
const NOTE = "Kiểm tra lại với sao kê tháng 3";

const root = () => viewerRoot() as HTMLElement;
const corner = () => byTestId("canvas-note-corner", root());
const popover = () => byTestId("canvas-note-popover", root());

function hover(row: number, col: number) {
  const p = cellPoint(row, col);
  grid().el.dispatchEvent(new MouseEvent("mousemove", { bubbles: true, clientX: p.x, clientY: p.y }));
}

/** Right-clicks (row, col) and opens the note box (Comment / Edit comment). */
async function noteBox(row: number, col: number): Promise<HTMLElement> {
  await clickCell(row, col);
  const at = cellPoint(row, col);
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: at.x, clientY: at.y, button: 2, buttons: 2 }));
  click(await menuItem("comment"));
  await frames(2);
  return waitFor(() => byTestId("canvas-note-dialog", root()), "the note box", 3000);
}

async function threadXml(abs: string): Promise<string> {
  const names = await zipNames(abs);
  const tc = names.find((n) => /^xl\/threadedComments\/threadedComment\d+\.xml$/.test(n));
  return tc ? ((await zipPart(abs, tc)) ?? "") : "";
}

async function reopenFile() {
  await openFromTree(OTHER);
  await sleep(400);
  await openFromTree(XLSX);
  await waitFor(() => version(), "the sheet layout again", 20_000);
  await waitFor(() => corner(), "the note corner again", 8000).catch(() => {});
}

const scenario: Scenario = {
  ref: "x-note-resolve",
  title: "Giải quyết và mở lại ghi chú ô: góc xám, thu gọn, còn sau khi mở lại file",
  async run(h: Harness) {
    const p = await projectWith(h, "Note resolve QA", [["grid-xlsx", XLSX], ["grid-xlsx", OTHER], ["xlsb-rich", XLSB]]);
    const abs = p.abs(XLSX);
    const notes = () => host().notes({ projectId: p.project.id, path: XLSX, sheet: SHEET });

    const first = await h.step("x-note-resolve-1", "Viết ghi chú trên B2", `Mở Grid.xlsx, chuột phải B2 > Bình luận, gõ "${NOTE}" và Lưu: B2 có góc đỏ.`, async (s) => {
      await openFromTree(XLSX);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 20_000);
      await noteBox(1, 1);
      typeInto(byTestId("canvas-note-text", root()) as unknown as HTMLInputElement, NOTE);
      const prev = version();
      click(byTestId("canvas-note-save", root())!);
      await settle(prev, "the note");
      await waitFor(() => corner(), "the red corner", 5000).catch(() => {});
      s.must(!!corner(), "B2 has a red corner");
      s.check(corner()?.dataset.done === undefined, "the corner is not muted");
    });
    if (!first) {
      for (const id of ["x-note-resolve-2", "x-note-resolve-3", "x-note-resolve-4", "x-note-resolve-5"]) h.skip(id, id, "", "skipped: step x-note-resolve-1 failed");
      return;
    }

    await h.step("x-note-resolve-2", "Giải quyết: góc xám, hộp nổi ghi Đã giải quyết", "Chuột phải B2 > Sửa bình luận > Giải quyết: hộp đóng, góc B2 chuyển xám; rê chuột lên B2 thấy nhãn Đã giải quyết và nội dung ghi chú; file có threadedComment done=\"1\".", async (s) => {
      const box = await noteBox(1, 1);
      const btn = box.querySelector<HTMLButtonElement>('[data-testid="canvas-note-resolve"]');
      s.must(!!btn && !btn.disabled, "the box has an enabled Resolve button");
      s.check(!!byTestId("canvas-note-resolve-help", root()), "Resolve has a [?] tip");
      const prev = version();
      click(btn!);
      await settle(prev, "the resolve");
      await waitFor(() => corner()?.dataset.done === "true", "the muted corner", 5000).catch(() => {});
      s.check(corner()?.dataset.done === "true", "the corner of B2 is muted");
      s.check(!byTestId("canvas-note-dialog", root()), "the box closes");
      await clickCell(5, 4);
      hover(1, 1);
      await waitFor(() => byTestId("canvas-note-popover-done", root()), "the resolved popover", 5000).catch(() => {});
      s.check(!!byTestId("canvas-note-popover-done", root()) && (popover()?.textContent ?? "").includes(NOTE), `the popover shows Resolved and the note (${popover()?.textContent?.trim()})`);
      const n = (await notes()).comments[0];
      s.check(n?.done === true && n.text === NOTE, `the note reads back resolved: ${JSON.stringify(n)}`);
      s.check(/done="1"/.test(await threadXml(abs)), "the file's threaded comment has done=\"1\"");
      await s.shot("resolved");
    });

    await h.step("x-note-resolve-3", "Mở lại file: ghi chú vẫn đã giải quyết, file hợp lệ", "Mở file khác rồi mở lại Grid.xlsx: góc B2 vẫn xám, hộp ghi chú hiện Đã giải quyết và nút Mở lại; Office verifier không thấy lỗi.", async (s) => {
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, `the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
      await reopenFile();
      s.check(corner()?.dataset.done === "true", "after reopening, the corner is still muted");
      const box = await noteBox(1, 1);
      s.check(!!box.querySelector('[data-testid="canvas-note-done"]'), "the box shows Resolved");
      s.check(box.querySelector<HTMLElement>('[data-testid="canvas-note-resolve"]')?.dataset.done === "true", "the button now reopens");
      s.check(!box.querySelector('[data-testid="canvas-note-reply"]'), "a resolved note has no reply field");
    });

    await h.step("x-note-resolve-4", "Mở lại ghi chú, lưu, mở lại file: góc đỏ trở lại", "Trong hộp ghi chú bấm Mở lại: góc B2 đỏ trở lại, file không còn done; mở lại Grid.xlsx: ghi chú vẫn mở.", async (s) => {
      const box = byTestId("canvas-note-dialog", root()) ?? (await noteBox(1, 1));
      const prev = version();
      click(box.querySelector<HTMLElement>('[data-testid="canvas-note-resolve"]')!);
      await settle(prev, "the reopen");
      await waitFor(() => corner() && corner()?.dataset.done === undefined, "the red corner", 5000).catch(() => {});
      s.check(!!corner() && corner()?.dataset.done === undefined, "the corner is red again");
      const xml = await threadXml(abs);
      s.check(xml.includes(NOTE) && !/done=/.test(xml), "the file's threaded comment is there and has no done");
      await reopenFile();
      const n = (await notes()).comments[0];
      s.check(n?.done === false && n.text === NOTE, `after reopening the note is open: ${JSON.stringify(n)}`);
      s.check(!!corner() && corner()?.dataset.done === undefined, "after reopening, the corner is red");
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, `the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
    });

    await h.step("x-note-resolve-5", "File .xlsb: nút Giải quyết bật", "Mở Rich.xlsb, chuột phải Doanh thu!A1 > Sửa bình luận: nút Giải quyết bật như với .xlsx, có mẹo [?] bên cạnh.", async (s) => {
      await openXls(XLSB, "Doanh thu");
      await waitFor(() => corner(), "the xlsb note corner", 8000).catch(() => {});
      const box = await noteBox(0, 0);
      const btn = box.querySelector<HTMLButtonElement>('[data-testid="canvas-note-resolve"]');
      s.check(!!btn && !btn.disabled, "Resolve is on in an .xlsb file");
      s.check(!!byTestId("canvas-note-resolve-help", root()), "its [?] tip is there");
      const buttons = Array.from(box.querySelectorAll<HTMLButtonElement>("button"));
      const cancel = buttons[buttons.length - 2];
      if (cancel) click(cancel);
      await s.shot("xlsb");
    });
  },
};

export default scenario;
