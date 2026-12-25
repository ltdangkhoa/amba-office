/**
 * A cell note in a binary `.xlsb` is answered and resolved in the note box, on the synthetic
 * `xlsb-rich` (note "Số liệu tạm" by Kế toán on Doanh thu!A1). Each write saves the file as
 * `.xlsb` with the thread in `xl/threadedComments/…` and the persons list. Reopening the file
 * shows the reply and the resolved state; Reopen clears it, which also survives reopening.
 */
import { byTestId, click, frames, sleep, typeInto, waitFor } from "../dom";
import { menuItem } from "../cellMenu";
import { fileBytes, openFromTree, projectWith, zipNames, zipPart } from "../files";
import { cellPoint, clickCell, grid, settle, version, viewerRoot } from "../grid";
import type { Harness } from "../harness";
import { host } from "../host";
import { openXls } from "../xls";
import type { Scenario } from "../scenario";

const XLSB = "desk/Rich.xlsb";
const OTHER = "desk/Other.xlsx";
const SHEET = "Doanh thu";
const FIRST = "Số liệu tạm";
const REPLY = "Đã đối chiếu với sao kê";

const root = () => viewerRoot() as HTMLElement;
const corner = () => byTestId("canvas-note-corner", root());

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

/** The file on disk is still a binary workbook. */
async function stillXlsb(abs: string): Promise<boolean> {
  const b = await fileBytes(abs);
  return b[0] === 0x50 && b[1] === 0x4b && (await zipNames(abs)).includes("xl/workbook.bin");
}

async function reopenFile() {
  await openFromTree(OTHER);
  await sleep(400);
  await openXls(XLSB, SHEET);
  await waitFor(() => version(), "the sheet layout again", 20_000);
  await waitFor(() => corner(), "the note corner again", 8000).catch(() => {});
}

const scenario: Scenario = {
  ref: "x-xlsb-note-reply",
  title: "Trả lời và giải quyết ghi chú trong file .xlsb, còn sau khi mở lại",
  async run(h: Harness) {
    const p = await projectWith(h, "Xlsb note reply QA", [["xlsb-rich", XLSB], ["grid-xlsx", OTHER]]);
    const abs = p.abs(XLSB);
    const notes = () => host().notes({ projectId: p.project.id, path: XLSB, sheet: SHEET });

    const first = await h.step("x-xlsb-note-reply-1", "Mở Rich.xlsb: A1 có ghi chú", `Mở Rich.xlsb, tab ${SHEET}: ô A1 có góc đỏ; chuột phải A1 > Sửa bình luận: hộp hiện ghi chú "${FIRST}", ô Trả lời và nút Giải quyết đang bật.`, async (s) => {
      await openXls(XLSB, SHEET);
      await waitFor(() => version(), "the sheet layout", 20_000);
      await waitFor(() => corner(), "the note corner", 8000).catch(() => {});
      s.must(!!corner(), "A1 has a red corner");
      const box = await noteBox(0, 0);
      s.must(!!box.querySelector('[data-testid="canvas-note-reply"]'), "the box has a reply field");
      const btn = box.querySelector<HTMLButtonElement>('[data-testid="canvas-note-resolve"]');
      s.must(!!btn && !btn.disabled, "Resolve is on in an .xlsb file");
      const field = box.querySelector<HTMLTextAreaElement>('[data-testid="canvas-note-text"]');
      s.check((box.textContent ?? "").includes(FIRST) || (field?.value ?? "").includes(FIRST), "the box shows the note");
    });
    if (!first) {
      for (const id of ["x-xlsb-note-reply-2", "x-xlsb-note-reply-3", "x-xlsb-note-reply-4", "x-xlsb-note-reply-5"]) h.skip(id, id, "", "skipped: step x-xlsb-note-reply-1 failed");
      return;
    }

    await h.step("x-xlsb-note-reply-2", "Trả lời: lưu vào file .xlsb", `Gõ "${REPLY}" vào ô Trả lời và bấm Trả lời: hộp đóng; file vẫn là .xlsb và có phần threadedComments (2 mục, mục trả lời trỏ về ghi chú gốc) cùng persons.`, async (s) => {
      const box = byTestId("canvas-note-dialog", root()) ?? (await noteBox(0, 0));
      typeInto(box.querySelector('[data-testid="canvas-note-reply"]') as HTMLInputElement, REPLY);
      const prev = version();
      click(byTestId("canvas-note-reply-send", root())!);
      await settle(prev, "the reply").catch(() => {});
      await waitFor(async () => (await notes()).comments[0]?.replies.length === 1, "the reply in the file", 8000).catch(() => {});
      const n = (await notes()).comments[0];
      s.check(n?.text === FIRST && n.replies.length === 1 && n.replies[0].text === REPLY, `the note and its reply: ${JSON.stringify(n)}`);
      s.check(!byTestId("canvas-note-dialog", root()), "the box closes after the reply");
      s.check(await stillXlsb(abs), "the file is still an .xlsb");
      const names = await zipNames(abs);
      s.check(names.includes("xl/persons/person.xml"), `the file has the persons part (${names.filter((x) => /thread|person/i.test(x)).join(", ")})`);
      const tc = await threadXml(abs);
      s.check((tc.match(/<threadedComment /g) ?? []).length === 2 && /parentId=/.test(tc) && tc.includes(REPLY), "the thread holds the note and the reply");
    });

    await h.step("x-xlsb-note-reply-3", "Giải quyết: góc xám, file có done", "Chuột phải A1 > Sửa bình luận > Giải quyết: hộp đóng, góc A1 chuyển xám; threadedComment trong file có done=\"1\".", async (s) => {
      const box = await noteBox(0, 0);
      const prev = version();
      click(box.querySelector<HTMLElement>('[data-testid="canvas-note-resolve"]')!);
      await settle(prev, "the resolve").catch(() => {});
      await waitFor(() => corner()?.dataset.done === "true", "the muted corner", 5000).catch(() => {});
      s.check(corner()?.dataset.done === "true", "the corner of A1 is muted");
      s.check(/done="1"/.test(await threadXml(abs)), "the file's threaded comment has done=\"1\"");
      s.check(await stillXlsb(abs), "the file is still an .xlsb");
      await s.shot("resolved");
    });

    await h.step("x-xlsb-note-reply-4", "Mở lại file: câu trả lời và trạng thái đã giải quyết còn nguyên", "Mở file khác rồi mở lại Rich.xlsb: góc A1 vẫn xám; hộp ghi chú hiện Đã giải quyết, nút Mở lại, và (khi mở rộng) câu trả lời.", async (s) => {
      await reopenFile();
      s.check(corner()?.dataset.done === "true", "after reopening, the corner is still muted");
      const n = (await notes()).comments[0];
      s.check(n?.done === true && n.replies.length === 1 && n.replies[0].text === REPLY, `after reopening: ${JSON.stringify(n)}`);
      const box = await noteBox(0, 0);
      s.check(!!box.querySelector('[data-testid="canvas-note-done"]'), "the box shows Resolved");
      s.check(box.querySelector<HTMLElement>('[data-testid="canvas-note-resolve"]')?.dataset.done === "true", "the button now reopens");
    });

    await h.step("x-xlsb-note-reply-5", "Mở lại ghi chú, lưu, mở lại file: góc đỏ trở lại", "Trong hộp ghi chú bấm Mở lại: góc A1 đỏ trở lại, file không còn done; mở lại Rich.xlsb: ghi chú vẫn mở và còn câu trả lời.", async (s) => {
      const box = byTestId("canvas-note-dialog", root()) ?? (await noteBox(0, 0));
      const prev = version();
      click(box.querySelector<HTMLElement>('[data-testid="canvas-note-resolve"]')!);
      await settle(prev, "the reopen").catch(() => {});
      await waitFor(() => corner() && corner()?.dataset.done === undefined, "the red corner", 5000).catch(() => {});
      s.check(!!corner() && corner()?.dataset.done === undefined, "the corner is red again");
      const xml = await threadXml(abs);
      s.check(xml.includes(REPLY) && !/done=/.test(xml), "the file's thread is there and has no done");
      await reopenFile();
      const n = (await notes()).comments[0];
      s.check(n?.done === false && n.replies.length === 1, `after reopening the note is open: ${JSON.stringify(n)}`);
      s.check(!!corner() && corner()?.dataset.done === undefined, "after reopening, the corner is red");
      s.check(await stillXlsb(abs), "the file is still an .xlsb");
      await s.shot("reopened");
    });
  },
};

export default scenario;
