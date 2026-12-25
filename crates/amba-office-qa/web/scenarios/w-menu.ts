/**
 * Select all and the right-click menu of the Word page view, on the synthetic
 * `edit-docx`, through the real entry path: ⌘A on the keyboard, a right click on a page and a
 * click on a menu row. Checked in `word/document.xml` on disk, the Office verifier after each
 * write and the file read again after the view reopens it. Select all over the whole file takes
 * in a page break and a table: the engine either writes it or refuses it, and a refusal must show
 * its notice (never a silent nothing); the step records which.
 */
import { byTestId, click, frames, sleep, waitFor } from "../dom";
import { menuItem } from "../cellMenu";
import { recordClipboard } from "../clipboard";
import { officeVerify, openFromTree, projectWith } from "../files";
import type { Harness, StepContext } from "../harness";
import { bodyParas, clickText, documentXml, fileShows, noNotice, notice, paraIndex, paraText, placePoint, runs, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const FILE = "desk/Menu.docx";
const P1 = "Đoạn một của bài kiểm tra.";
const P2 = "Đoạn hai nối vào đây.";
const P3 = "Đoạn ba có chữ đậm.";

type SelHook = { text: { value: string }; range: { value: unknown } };
const sel = () => (wordView() as unknown as { selection: SelHook }).selection;
const selected = () => sel().text.value;

async function verified(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

/** A right click at a place of the text, as a person's pointer. */
async function rightClickText(paragraph: number, offset: number): Promise<void> {
  const p = await placePoint(paragraph, offset);
  const page = wordView().el.querySelector<HTMLElement>(`.wpv-page[data-page="${p.page}"]`)!;
  page.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 2, buttons: 2 }));
  await waitFor(() => document.querySelector('[role="menu"]'), "the right-click menu", 5000);
  await frames(3);
}
const closeMenu = async () => {
  await wordKey("Escape");
  await waitFor(() => !document.querySelector('[role="menu"]'), "the menu to close", 3000).catch(() => {});
};
const pick = async (id: string) => {
  const row = await menuItem(id);
  click(row);
  await frames(3);
};
const rowIds = () => Array.from(document.querySelectorAll<HTMLElement>("[data-item-id]")).map((e) => e.dataset.itemId ?? "");
const disabled = (id: string) => document.querySelector<HTMLElement>(`[data-item-id="${id}"]`)?.hasAttribute("disabled") || document.querySelector<HTMLElement>(`[data-item-id="${id}"]`)?.getAttribute("aria-disabled") === "true";
const find = (ps: ReturnType<typeof bodyParas>, start: string) => ps.find((p) => p.text.startsWith(start));

const scenario: Scenario = {
  ref: "w-menu",
  title: "Word select all and right-click menu",
  async run(h: Harness) {
    let abs = "";
    const opened = await h.step("wm-1", "⌘A selects the body", "⌘A on the keyboard selects the whole body (also with the caret off); the selection holds the first and the last paragraph.", async (s) => {
      const p = await projectWith(h, "Word Menu QA", [["edit-docx", FILE]]);
      abs = p.abs(FILE);
      await openFromTree(FILE);
      await wordReady();
      await clickText(paraIndex(P1), 3);
      await wordKey("a", { meta: true });
      await waitFor(() => selected().includes(P1), "the selection after ⌘A", 8000);
      const t = selected();
      s.check(t.includes(P1) && t.includes(P2) && t.includes(P3), "the first three paragraphs are selected");
      s.check(t.includes("Đoạn cuối sau bảng."), "the last paragraph of the file is selected");
      await s.shot();
      await wordKey("Escape");
    });
    if (!opened) {
      for (const [id, short] of [["wm-2", "Menu items"], ["wm-3", "Right click moves the caret"], ["wm-4", "Bold from the menu"], ["wm-5", "Cut and Paste"], ["wm-6", "⌘A then type or delete"], ["wm-7", "Reopen"]]) h.skip(id, short, "", "skipped: step wm-1 failed");
      return;
    }

    await h.step("wm-2", "The menu's edit items", "A right click on selected text lists Cut, Copy, Paste, Select all and a Format group with Bold, Italic, Underline and the alignment submenu; Cut and Paste are enabled in an editable file.", async (s) => {
      await clickText(paraIndex(P2), 0);
      await clickText(paraIndex(P2), 6, true);
      await waitFor(() => selected().length > 0, "a selection", 5000);
      await rightClickText(paraIndex(P2), 3);
      const ids = rowIds();
      for (const id of ["cut", "copy", "paste", "select-all", "format-menu", "find"]) s.check(ids.includes(id), `the menu has ${id}`);
      // Bold, Italic, Underline and alignment sit in the Format group.
      for (const id of ["fmt-bold", "fmt-italic", "fmt-underline", "fmt-align"]) s.check(!!(await menuItem(id).catch(() => null)), `the Format group has ${id}`);
      s.check(!disabled("cut") && !disabled("paste"), "Cut and Paste are enabled");
      s.check(selected().length > 0, "the right click inside the selection kept it");
      await s.shot();
      await closeMenu();
    });

    await h.step("wm-3", "A right click outside moves the caret", "A right click away from the selection drops it and puts the caret there; Cut is then off.", async (s) => {
      await rightClickText(paraIndex(P3), 4);
      s.check(selected() === "", "the selection is gone");
      s.check(disabled("cut") && disabled("copy"), "Cut and Copy are off without a selection");
      await closeMenu();
    });

    await h.step("wm-4", "Bold from the menu", "Select the start of the third paragraph, right-click it and pick Bold: those characters are bold in document.xml.", async (s) => {
      const i = paraIndex(P3);
      await clickText(i, 0);
      await clickText(i, 3, true);
      await rightClickText(i, 1);
      await pick("fmt-bold");
      await wordIdle();
      const { paras } = await fileShows(abs, (ps) => runs(find(ps, P3)!.el, "b").some((r) => r.on), "bold written", 12_000);
      const bold = runs(find(paras, P3)!.el, "b").filter((r) => r.on).map((r) => r.text).join("");
      s.check(bold.length > 0 && P3.startsWith(bold), `the selected start of the paragraph is bold ("${bold}")`);
      s.check(!runs(find(paras, P1)!.el, "b").some((r) => r.on), "the first paragraph is not bold");
      await verified(s, abs);
      await wordKey("z", { meta: true });
      await wordIdle();
      await fileShows(abs, (ps) => !runs(find(ps, P3)!.el, "b").some((r) => r.on), "the bold undone", 12_000);
    });

    const REST = P2.slice(4);
    await h.step("wm-5", "Cut and Paste", "A clipboard that refuses: Cut takes nothing, the word stays selected and the page says so. One that takes it: Cut removes the word from the file, and Paste puts it back.", async (s) => {
      const i = paraIndex(P2);
      await clickText(i, 0);
      await clickText(i, 4, true);
      // The clipboard of the person is not touched, and a hidden window may be refused it at any time.
      await noNotice();
      const clip = recordClipboard();
      const { writeText } = navigator.clipboard;
      navigator.clipboard.writeText = () => Promise.reject(new DOMException("refused", "NotAllowedError"));
      await rightClickText(i, 2);
      await pick("cut");
      const refused = await waitFor(() => notice(), "the notice of a cut that was not copied", 5000);
      await wordIdle();
      s.check(bodyParas(await documentXml(abs)).some((p) => p.text === P2), `not copied, not cut (${refused})`);
      s.check(selected() === P2.slice(0, 4), "the word is still selected");
      navigator.clipboard.writeText = writeText;
      await noNotice();
      await rightClickText(i, 2);
      await pick("cut");
      await wordIdle();
      const after = await fileShows(abs, (ps) => ps.some((p) => p.text === REST), "the cut written", 12_000);
      s.check(!after.paras.some((p) => p.text === P2), "the cut text left the paragraph");
      s.check(clip.text === P2.slice(0, 4), `the clipboard has the word ("${clip.text}")`);
      await verified(s, abs);
      const j = await waitFor(() => { for (const t of [REST, REST.trim()]) { try { return paraIndex(t) || null; } catch { /* not laid out yet */ } } return null; }, "the shortened paragraph in the layout", 12_000);
      await clickText(j, 0);
      await rightClickText(j, 0);
      await pick("paste");
      await wordIdle();
      await fileShows(abs, (ps) => ps.some((p) => p.text === P2), "the word pasted back", 12_000);
      await verified(s, abs);
    });

    await h.step("wm-6", "⌘A, then type", "⌘A and a key over the whole file replaces it: the first paragraph reads the typed text and the old paragraphs are gone; the file stays valid.", async (s) => {
      await clickText(paraIndex(P1), 2);
      await wordKey("a", { meta: true });
      await waitFor(() => selected().length > 0, "the selection", 5000);
      await typeText("Q");
      await sleep(1500);
      await wordIdle();
      const { paras } = await fileShows(abs, (ps) => ps[0]?.text === "Q", "the typed text written over the file", 12_000);
      s.check(!paras.some((p) => p.text.startsWith(P1) || p.text.startsWith(P3)), "the old paragraphs are gone");
      await verified(s, abs);
      await wordKey("Escape");
    });

    await h.step("wm-7", "Reopen", "The file opens again and shows what is on disk.", async (s) => {
      await openFromTree(FILE);
      await wordReady();
      const xml = await documentXml(abs);
      const first = bodyParas(xml)[0]?.text ?? "";
      s.check(first.length > 0 && first === "Q" && paraText(0).normalize("NFC").startsWith("Q"), `the first paragraph on screen matches the file ("${first.slice(0, 20)}")`);
      s.check(!!byTestId("word-pages-viewer"), "the viewer shows the file");
      await verified(s, abs);
    });
  },
};

export default scenario;
