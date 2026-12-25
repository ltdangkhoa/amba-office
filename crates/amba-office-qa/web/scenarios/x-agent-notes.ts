/**
 * The answer to somebody else's note, on the synthetic `grid-xlsx` (sheet "Grid", cells
 * `R<row><col>`). B2 has a note; it is answered in the note box; the saved file holds a threaded
 * comment (thread + persons parts) that passes the office verifier and reads back after
 * reopening. An app whose agent writes notes gives the steps around these two.
 */
import { byTestId, click, frames, sleep, testId, typeInto, waitFor } from "../dom";
import { menuItem } from "../cellMenu";
import { officeVerify, openFromTree, projectWith, zipNames, zipPart } from "../files";
import { cellPoint, clickCell, grid, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness } from "../harness";
import { host, type QaPlace } from "../host";
import type { Scenario } from "../scenario";

const XLSX = "desk/Grid.xlsx";
const OTHER = "desk/Other.xlsx";
const SHEET = "Grid";
/** The note on B2, and the answer. */
export const NOTE = "Số này lấy từ sao kê tháng 3";
export const REPLY = "Đã đối chiếu, khớp với sổ cái";

const root = () => viewerRoot() as HTMLElement;
const popover = () => byTestId("canvas-note-popover", root());
/** The notes that the popover shows. */
export const entries = () => Array.from(popover()?.querySelectorAll<HTMLElement>('[data-testid="canvas-note-entry"]') ?? []);

/** Moves the pointer over cell (row, col): the grid shows that cell's note. */
export function hover(row: number, col: number) {
  const p = cellPoint(row, col);
  grid().el.dispatchEvent(new MouseEvent("mousemove", { bubbles: true, clientX: p.x, clientY: p.y }));
}

export interface NoteAnswerApp {
  title?: string;
  /** Who signed the note on B2, and whether the app shows it as an agent's. */
  author: string;
  byAgent: boolean;
  /** Puts the note on B2 of the open file, in steps of the app's own. False when it is not there: the scenario ends. */
  write(h: Harness, f: SheetFile, p: QaPlace): Promise<boolean>;
  /** Steps of the app's own on the answered note. */
  after?(h: Harness): Promise<void>;
}

/** Opens the workbook the note is in. */
export async function openNotes() {
  await openFromTree(XLSX);
  await testId("canvas-sheet-viewer", document, 20_000);
  await waitFor(() => version(), "the sheet layout", 20_000);
}

const SOMEBODY: NoteAnswerApp = {
  author: "Kế toán",
  byAgent: false,
  async write(_h, f) {
    await openNotes();
    const prev = version();
    await host().writeThread(f, { row: 1, col: 1 }, "Kế toán", [NOTE]);
    await settle(prev, "the note").catch(() => {});
    return true;
  },
};

export const noteAnswer = ({ title = "Trả lời ghi chú của người khác trong hộp ghi chú", author, byAgent, write, after }: NoteAnswerApp = SOMEBODY): Scenario => ({
  ref: "x-agent-notes",
  title,
  async run(h: Harness) {
    const p = await projectWith(h, "Agent notes QA", [["grid-xlsx", XLSX], ["grid-xlsx", OTHER]]);
    const abs = p.abs(XLSX);
    const f: SheetFile = { projectId: p.project.id, path: XLSX, sheet: SHEET };
    const notes = () => host().notes(f);
    if (!(await write(h, f, p))) return;

    await h.step("x-agent-notes-3", "Chủ file trả lời trong hộp ghi chú", `Chuột phải B2 > Sửa bình luận: hộp hiện ghi chú đang có; gõ "${REPLY}" vào ô Trả lời và bấm Trả lời: ghi chú giờ có 2 mục, mục sau là của bạn.`, async (s) => {
      await clickCell(1, 1);
      const at = cellPoint(1, 1);
      grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: at.x, clientY: at.y, button: 2, buttons: 2 }));
      click(await menuItem("comment"));
      await frames(2);
      const box = await waitFor(() => byTestId("canvas-note-dialog", root()), "the note box", 3000);
      // A note of an agent is shown as an entry of a thread, one of a person in the field that changes it.
      const field = box.querySelector<HTMLTextAreaElement>('[data-testid="canvas-note-text"]');
      s.check(byAgent ? !!box.querySelector('[data-testid="canvas-note-thread-entry"][data-agent="true"]') : field?.value === NOTE, "the box shows the first note");
      typeInto(byTestId("canvas-note-reply", root()) as unknown as HTMLInputElement, REPLY);
      const prev = version();
      click(byTestId("canvas-note-reply-send", root())!);
      await settle(prev, "the reply").catch(() => {});
      await waitFor(async () => (await notes()).comments[0]?.replies.length === 1, "the reply in the file", 8000).catch(() => {});
      const n = (await notes()).comments[0];
      s.check(n?.byAgent === byAgent && n?.author === author, `the note is still that of ${n?.author}`);
      s.check(n?.replies.length === 1 && n.replies[0].text === REPLY && !n.replies[0].byAgent, `the reply: ${JSON.stringify(n?.replies)}`);
      s.check(!byTestId("canvas-note-dialog", root()), "the box closes after the reply");
    });

    await h.step("x-agent-notes-4", "Lưu, mở lại: chuỗi ghi chú còn nguyên, file hợp lệ", "File có phần threadedComments (2 mục, mục trả lời trỏ về ghi chú gốc) và persons; Office verifier không thấy lỗi. Mở file khác rồi mở lại Grid.xlsx: rê chuột lên B2 thấy cả ghi chú gốc và câu trả lời.", async (s) => {
      const names = await zipNames(abs);
      const tcName = names.find((n) => /^xl\/threadedComments\/threadedComment\d+\.xml$/.test(n)) ?? "";
      s.check(!!tcName && names.includes("xl/persons/person.xml"), `the file has the thread and persons parts (${names.filter((n) => /thread|person|comments/i.test(n)).join(", ")})`);
      const tc = (await zipPart(abs, tcName)) ?? "";
      s.check((tc.match(/<threadedComment /g) ?? []).length === 2 && /parentId=/.test(tc) && tc.includes(REPLY), "the thread holds the note and the reply");
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, `the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
      await openFromTree(OTHER);
      await sleep(400);
      await openFromTree(XLSX);
      await waitFor(() => version(), "the sheet layout again", 20_000);
      await waitFor(() => byTestId("canvas-note-corner", root()), "the red corner again", 8000).catch(() => {});
      await clickCell(5, 4);
      hover(1, 1);
      await waitFor(() => entries().length === 2, "the thread in the popover", 5000).catch(() => {});
      const texts = entries().map((e) => e.textContent ?? "");
      s.check(texts.length === 2 && texts[0].includes(NOTE) && texts[1].includes(REPLY), `the popover after reopening: ${texts.map((t) => t.trim()).join(" / ")}`);
    });

    await after?.(h);
  },
});

export default noteAnswer();
