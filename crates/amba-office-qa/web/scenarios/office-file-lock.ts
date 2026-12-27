/**
 * A file the app's policy locks (under `sources/`) opens read-only in the Word, sheet
 * and slide canvases and refuses every edit before the first key. The synthetic fixtures
 * (`edit-docx`, `grid-xlsx`, `deck-pptx`) are written under `sources/` and, as controls, under
 * `desk/`. On each locked file a person clicks into the content and tries typing, ⌘B, cut,
 * paste, Delete, Enter and ⌘Z on the viewer's own input (as the keyboard sends them); no write
 * IPC may leave (the IPC transport is traced as `wordFeel.ts` does), no refusal or rollback
 * notice may show, the file bytes stay the same and the lock badge is on screen. The copies on
 * the desk still edit.
 */
import { byTestId, frames, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes } from "../files";
import { clickCell, grid, version } from "../grid";
import type { Harness, StepContext } from "../harness";
import { hostCan } from "../host";
import { stripShows, viewer } from "../slides";
import { clickText, paraIndex, typeText, wordKey, wordReady, wordView } from "../word";
import { callsIn, traceIpc } from "../wordFeel";
import type { Scenario } from "../scenario";

const DOCX = { locked: "sources/Locked_source.docx", copy: "desk/Locked_copy.docx" };
const XLSX = { locked: "sources/Locked_source.xlsx", copy: "desk/Locked_copy.xlsx" };
const PPTX = { locked: "sources/Locked_source.pptx", copy: "desk/Locked_copy.pptx" };
const P1 = "Đoạn một của bài kiểm tra";
/** A command that writes the file: the verbs the Office write commands are named with. */
const WRITES = /(^|_)(edit|write|save|revert|paste|split|merge|format|insert|delete|replace|sort|fill|resize|apply|undo|redo|update|move|create|add|set|shift|remove|review|break|tidy)(_|$)/;

/** Commands named like a write that only read: the layout delta and the format at the caret. */
const READS = new Set(["docx_page_layout_update", "docx_run_format"]);

/** The write commands sent since `t0` (none while a locked file is tried). */
const writesSince = (t0: number) => callsIn(t0, performance.now()).map((c) => c.cmd).filter((c) => WRITES.test(c) && !READS.has(c));

const pasteInto = (el: EventTarget, text: string) => {
  const data = new DataTransfer();
  data.setData("text/plain", text);
  el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
};

/** The shared proof after the keys: no write, no change on disk, the badge up. */
async function stayedLocked(s: StepContext, abs: string, before: Uint8Array, t0: number, badge: () => HTMLElement | null) {
  await sleep(1200);
  const writes = writesSince(t0);
  s.check(writes.length === 0, `no write command was sent (${writes.join(", ") || "none"})`);
  s.check(sameBytes(await fileBytes(abs), before), "the file bytes are unchanged");
  s.check(!!badge(), "the lock badge is on screen");
}

export interface LockApp {
  /** The badge that says the file in this viewer is locked; null when it shows none. */
  badge: (viewerEl: HTMLElement | null) => HTMLElement | null;
  /** The bar over the viewer that holds the page zoom, as a selector. */
  header: string;
}

/** For an app that locks the files under `sources/`. */
export const fileLock = ({ badge: hostBadge, header }: LockApp): Scenario => ({
  ref: "office-file-lock",
  title: "A locked source file opens read-only in Word, Excel and Slides: nothing is sent before the first key",
  async run(h: Harness) {
    h.stepDeadlineMs = 90_000;
    traceIpc();
    const p = await projectWith(h, "File Lock QA", [
      ["edit-docx", DOCX.locked],
      ["edit-docx", DOCX.copy],
      ["grid-xlsx", XLSX.locked],
      ["grid-xlsx", XLSX.copy],
      ["deck-pptx", PPTX.locked],
      ["deck-pptx", PPTX.copy],
    ]);

    await h.step("lock-1", "Word: file nguồn không sửa được", "Mở Locked_source.docx trong sources/: thanh có nhãn khóa. Bấm vào chữ rồi gõ, ⌘B, ⌘X, dán, Backspace, Enter, ⌘Z: không có gì được ghi, không có thông báo lỗi hay hoàn tác, file không đổi.", async (s) => {
      const abs = p.abs(DOCX.locked);
      const before = await fileBytes(abs);
      await openFromTree(DOCX.locked);
      await wordReady();
      const badge = () => hostBadge(wordView().el);
      await waitFor(badge, "the lock badge", 10_000);
      s.check(!byTestId("word-edit-state", wordView().el), "no editable-state badge beside the lock");
      s.check(!byTestId("word-locked", wordView().el), "the viewer adds no second badge (the header has the one)");
      s.check(["home", "insert", "page", "table"].every((id) => !byTestId(`tool-tab-${id}`, wordView().el)) && !!byTestId("tool-tab-view", wordView().el), "of the Word toolbar only the View tab is there on the locked file");
      s.check(!!document.querySelector(`${header} [data-testid='word-pages-zoom']`), "page zoom sits in the preview header");
      const t0 = performance.now();
      await clickText(paraIndex(P1), 3);
      await typeText("x");
      await wordKey("b", { meta: true });
      await wordKey("x", { meta: true });
      pasteInto(byTestId("word-type-input", wordView().el) ?? wordView().el, "dán");
      await wordKey("Backspace");
      await wordKey("Enter");
      await wordKey("z", { meta: true });
      const notice = byTestId("word-edit-notice", wordView().el);
      s.check(!notice || !notice.classList.contains("warn"), `no warning notice (${notice?.textContent?.trim() ?? "none"})`);
      await stayedLocked(s, abs, before, t0, badge);
      await s.shot("word-locked");
    });

    await h.step("lock-2", "Excel: file nguồn không sửa được", "Mở Locked_source.xlsx trong sources/: thanh công thức có nhãn khóa. Chọn ô rồi gõ, F2, Delete, ⌘X, dán, ⌘Z, bấm đôi: ô không vào chế độ sửa, không có gì được ghi, file không đổi. Phím mũi tên vẫn di chuyển ô.", async (s) => {
      const abs = p.abs(XLSX.locked);
      const before = await fileBytes(abs);
      await openFromTree(XLSX.locked);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 20_000);
      const badge = () => hostBadge(grid().el);
      await waitFor(badge, "the lock badge", 10_000);
      const t0 = performance.now();
      await clickCell(1, 3);
      const g = grid();
      press("5", {}, g.el);
      press("F2", {}, g.el);
      press("Delete", {}, g.el);
      press("x", { meta: true }, g.el);
      press("z", { meta: true }, g.el);
      pasteInto(g.el, "9");
      g.el.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true }));
      await frames(3);
      s.check(!byTestId("canvas-cell-editor"), "no cell editor opened");
      const row = g.range.value.firstRow;
      press("ArrowDown", {}, g.el);
      await waitFor(() => g.range.value.firstRow === row + 1, "the selection to move down", 3000);
      await stayedLocked(s, abs, before, t0, badge);
      await s.shot("sheet-locked");
    });

    await h.step("lock-3", "Slides: file nguồn không sửa được", "Mở Locked_source.pptx trong sources/: thanh trên có nhãn khóa. Bấm đôi vào tiêu đề rồi gõ, Enter, Delete, ⌘Z: không có ô nhập, không ghi gì, file không đổi.", async (s) => {
      const abs = p.abs(PPTX.locked);
      const before = await fileBytes(abs);
      await openFromTree(PPTX.locked);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(6, 20_000);
      const badge = () => hostBadge(viewer());
      await waitFor(badge, "the lock badge", 10_000);
      const t0 = performance.now();
      await doubleClickTitle(p.project.id, PPTX.locked);
      const root = viewer()!;
      for (const [key, meta] of [["a", false], ["Enter", false], ["F2", false], ["Delete", false], ["z", true]] as const) press(key, { meta }, root);
      await frames(3);
      s.check(!root.querySelector('[data-testid="slide-typing-input"]'), "no typing input opened");
      s.check(!root.querySelector('[data-testid="slides-edit-notice"]'), "no notice shown");
      await stayedLocked(s, abs, before, t0, badge);
      await s.shot("slides-locked");
    });

    await h.step("lock-4", "Bản sao ngoài sources/ vẫn sửa được", "Mở bản sao của ba file trong Bàn làm việc: không có nhãn khóa; gõ vào Word và Excel ghi vào file, bấm đôi tiêu đề Slides mở ô nhập.", async (s) => {
      await openFromTree(DOCX.copy);
      await wordReady();
      s.check(!hostBadge(wordView().el), "the Word copy has no lock badge");
      s.check(!!byTestId("tool-tab-home", wordView().el) && !!byTestId("office-format-bar", wordView().el), "the Word toolbar has its Home tab on the unlocked copy");
      const wordAbs = p.abs(DOCX.copy);
      const wordBefore = await fileBytes(wordAbs);
      await clickText(paraIndex(P1), 3);
      await typeText("x");
      await waitFor(async () => !sameBytes(await fileBytes(wordAbs), wordBefore), "the Word copy written", 15_000);

      await openFromTree(XLSX.copy);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 20_000);
      s.check(!hostBadge(grid().el), "the sheet copy has no lock badge");
      const sheetAbs = p.abs(XLSX.copy);
      const sheetBefore = await fileBytes(sheetAbs);
      await clickCell(1, 3);
      press("5", {}, grid().el);
      const ed = await testId("canvas-cell-editor", document, 5000);
      press("Enter", {}, ed);
      await waitFor(async () => !sameBytes(await fileBytes(sheetAbs), sheetBefore), "the sheet copy written", 15_000);

      await openFromTree(PPTX.copy);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(6, 20_000);
      s.check(!hostBadge(viewer()), "the slide copy has no lock badge");
      await doubleClickTitle(p.project.id, PPTX.copy);
      await waitFor(() => viewer()?.querySelector('[data-testid="slide-typing-input"]'), "the slide typing input", 5000);
      await s.shot("copies-edit");
    });
  },
});

/** A double-click on slide 1's title, as the WebView sends it (two presses, then `dblclick`). */
async function doubleClickTitle(projectId: string, rel: string) {
  const layout = await (hostCan("slideLayout")({ projectId, path: rel }, "vi") as Promise<{ width: number; texts: Array<{ slide: number; shapePara: number | null; rect: { x: number; y: number; w: number; h: number } }> }>);
  const line = layout.texts.find((t) => t.slide === 0 && t.shapePara === 0);
  const main = viewer()?.querySelector<HTMLElement>('[data-testid="slides-main"]');
  if (!line || !main) throw new Error("no title line or slide on screen");
  const r = main.getBoundingClientRect();
  const k = r.width / layout.width;
  const x = r.left + (line.rect.x + Math.min(line.rect.w / 4, 40)) * k;
  const y = r.top + (line.rect.y + line.rect.h / 2) * k;
  const fire = (type: string, target: EventTarget) => {
    const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") ? 1 : 0, pointerId: 1, pointerType: "mouse", isPrimary: true };
    target.dispatchEvent(new (type.startsWith("pointer") ? PointerEvent : MouseEvent)(type, init));
  };
  await sleep(600);
  for (let i = 0; i < 2; i++) {
    fire("pointerdown", main);
    fire("mousedown", main);
    fire("pointerup", window);
    fire("mouseup", main);
    fire("click", main);
    await sleep(40);
  }
  fire("dblclick", main);
  await frames(2);
}
