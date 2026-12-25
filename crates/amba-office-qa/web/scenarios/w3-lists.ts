/**
 * Bullet and numbered lists and list levels in the Word page view, on the synthetic
 * `edit-docx`: bullets on a paragraph (the bar), Enter adds an item, Tab indents it, Shift+Tab
 * outdents it, the bar switches it to numbering, Enter on an empty item ends the list and
 * Backspace at an item's start removes its marker. Checked in `word/document.xml` and
 * `word/numbering.xml` on disk (numPr, ilvl, numId), the Office verifier after each write and
 * the layout read back from the file.
 */
import { byTestId, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { pressControl } from "../grid";
import type { Harness, StepContext } from "../harness";
import { bodyParas, clickText, documentXml, fileShows, paraIndex, pPrAttr, runs, typeText, wordIdle, wordKey, wordReady, wordView, type BodyPara } from "../word";
import { withPagesHeld } from "../pagesHeld";
import { LAYOUT_CALLS, traceIpc, typedAnswered, type LayoutCalls } from "../wordFeel";
import { allLabels, drawnWithoutLabel, labelBox, patchKeeps } from "../wordLabels";
import type { Scenario } from "../scenario";

const FILE = "desk/Danh sach.docx";
const P1 = "Đoạn một của bài kiểm tra";
const ITEM = "Mục thứ hai";
const W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

async function verified(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

/** `{ id, lvl }` of the paragraph's `w:numPr`, or null outside a list. */
function numPr(p: BodyPara | undefined): { id: string; lvl: string } | null {
  const n = p?.el.getElementsByTagNameNS(W, "numPr")[0];
  if (!n) return null;
  const val = (name: string) => n.getElementsByTagNameNS(W, name)[0]?.getAttributeNS(W, "val") ?? "";
  return { id: val("numId"), lvl: val("ilvl") };
}

const find = (ps: BodyPara[], text: string) => ps.find((p) => p.text.startsWith(text));
const show = (n: ReturnType<typeof numPr>) => (n ? `numId ${n.id} level ${n.lvl}` : "no list");

/** Waits until the format bar's toggle `id` reads on (the readout follows the caret). */
const pressed = (id: string, on = true) => waitFor(() => (byTestId(`fb-${id}`, wordView().el)?.getAttribute("aria-pressed") === "true") === on, `${id} ${on ? "on" : "off"} in the bar`, 8000);

/** x (points) where the item's text starts on page 1, 0 when it is not painted. */
function itemX(): number {
  for (const l of wordView().textOf(0)?.lines ?? []) {
    const at = l.chars.map((c) => c.ch).join("").indexOf(ITEM);
    if (at >= 0) return l.chars[at]?.x0 ?? 0;
  }
  return 0;
}

/** Steps w3l-1 to w3l-7: the list buttons and keys on the synthetic `edit-docx`. */
async function basics(h: Harness) {
  let abs = "";
  const opened = await h.step("w3l-1", "Bullets on a paragraph", "The Bullets button turns the paragraph into a bullet list item (numPr, level 0), created in the file when it has no list.", async (s) => {
    const p = await projectWith(h, "Word Lists QA", [["edit-docx", FILE]]);
    abs = p.abs(FILE);
    await openFromTree(FILE);
    await wordReady();
    await clickText(paraIndex(P1), Array.from(P1).length + 1);
    await pressControl("bullets");
    const { paras } = await fileShows(abs, (ps) => !!numPr(find(ps, P1)), "the bullet written");
    const n = numPr(find(paras, P1));
    s.check(n?.lvl === "0", `the paragraph is in a list at level 0 (${show(n)})`);
    const num = await zipPart(abs, "word/numbering.xml");
    s.check(!!num && /w:numFmt w:val="bullet"/.test(num), "numbering.xml defines a bullet list");
    await pressed("bullets");
    await verified(s, abs);
    await s.shot();
  });
  if (!opened) {
    for (const [id, short] of [["w3l-2", "Enter adds an item"], ["w3l-3", "Tab indents"], ["w3l-4", "Shift+Tab outdents"], ["w3l-5", "Switch to numbering"], ["w3l-6", "Enter on an empty item ends the list"], ["w3l-7", "Backspace removes the marker"]]) h.skip(id, short, "", "skipped: step w3l-1 failed");
    return;
  }

  let bulletId = "";
  await h.step("w3l-2", "Enter adds an item", "Enter at the end of the item and typing makes a second bullet item with the same list.", async (s) => {
    const first = numPr(find(bodyParas(await documentXml(abs)), P1));
    bulletId = first?.id ?? "";
    await wordKey("Enter");
    await typeText(ITEM);
    await wordIdle();
    const { paras } = await fileShows(abs, (ps) => !!find(ps, ITEM), "the new item written", 12_000);
    const n = numPr(find(paras, ITEM));
    s.check(!!n && n.id === bulletId && n.lvl === "0", `the new paragraph stays in the list (${show(n)}, list ${bulletId})`);
    await verified(s, abs);
    await s.shot();
  });

  await h.step("w3l-3", "Tab indents", "Tab at the item's start moves it to level 1 and keeps the list; the layout draws it further in.", async (s) => {
    // Inside the item's text Tab types a tab, as in Word.
    await settled();
    await clickText(paraIndex(ITEM), 0);
    await pressed("bullets");
    const x0 = itemX();
    s.must(x0 > 0, "the item is drawn before Tab");
    await wordKey("Tab");
    const { paras } = await fileShows(abs, (ps) => numPr(find(ps, ITEM))?.lvl === "1", "the level written");
    const n = numPr(find(paras, ITEM));
    s.check(n?.id === bulletId && n?.lvl === "1", `the item is at level 1 of the same list (${show(n)})`);
    await wordIdle();
    const x1 = await waitFor(() => (itemX() > x0 ? itemX() : null), "the item drawn further in", 8000).catch(() => 0);
    s.check(x1 > x0, `the item text moved in (${Math.round(x0)} to ${Math.round(x1)} pt)`);
    await verified(s, abs);
    await s.shot();
  });

  await h.step("w3l-4", "Shift+Tab outdents", "Shift+Tab moves the item back to level 0.", async (s) => {
    await wordKey("Tab", { shift: true });
    const { paras } = await fileShows(abs, (ps) => numPr(find(ps, ITEM))?.lvl === "0", "the level written");
    const n = numPr(find(paras, ITEM));
    s.check(n?.id === bulletId && n?.lvl === "0", `the item is back at level 0 (${show(n)})`);
    await verified(s, abs);
  });

  let numberId = "";
  await h.step("w3l-5", "Switch to numbering", "The Numbering button changes the second item to a numbered list; the first item stays a bullet.", async (s) => {
    await pressControl("numbering");
    const { paras } = await fileShows(abs, (ps) => { const n = numPr(find(ps, ITEM)); return !!n && n.id !== bulletId; }, "the numbering written");
    const n = numPr(find(paras, ITEM));
    numberId = n?.id ?? "";
    s.check(!!n && n.id !== bulletId, `the item is in another list (${show(n)}, bullets ${bulletId})`);
    s.check(numPr(find(paras, P1))?.id === bulletId, "the first item is still a bullet");
    const num = await zipPart(abs, "word/numbering.xml");
    s.check(!!num && /w:numFmt w:val="decimal"/.test(num), "numbering.xml defines a numbered list");
    await pressed("numbering");
    await verified(s, abs);
    await s.shot();
  });

  await h.step("w3l-6", "Enter on an empty item ends the list", "Enter makes an empty numbered item; Enter again on it takes it out of the list instead of adding another.", async (s) => {
    // At the item's end the split leaves the new item empty.
    await clickText(paraIndex(ITEM), Array.from(ITEM).length);
    await wordKey("Enter");
    await wordIdle();
    await fileShows(abs, (ps) => { const i = ps.findIndex((p) => p.text.startsWith(ITEM)); return i >= 0 && ps[i + 1]?.text === "" && numPr(ps[i + 1])?.id === numberId; }, "an empty numbered item", 12_000);
    await wordKey("Enter");
    await wordIdle();
    const { paras } = await fileShows(abs, (ps) => { const i = ps.findIndex((p) => p.text.startsWith(ITEM)); return i >= 0 && ps[i + 1]?.text === "" && !numPr(ps[i + 1]); }, "the empty item out of the list", 12_000);
    const i = paras.findIndex((p) => p.text.startsWith(ITEM));
    s.check(!numPr(paras[i + 1]), "the empty paragraph has no list");
    s.check(paras[i + 2]?.text !== "" || !numPr(paras[i + 2]), "no second empty item was added");
    s.check(wordView().editor.undoStack.value.slice(-1)[0]?.kind === "list", "ending the list is one undo step");
    await verified(s, abs);
    await s.shot();
  });

  await h.step("w3l-7", "Backspace removes the marker first", "Backspace at the start of the numbered item takes the number off; the text stays in its paragraph. The saved file keeps the first item's bullet.", async (s) => {
    await clickText(paraIndex(ITEM), 0);
    await pressed("numbering");
    const before = await fileBytes(abs);
    await wordKey("Backspace");
    await waitFor(async () => !sameBytes(await fileBytes(abs), before), "the marker removal written", 10_000);
    await wordIdle();
    await sleep(200);
    const xml = await documentXml(abs);
    const paras = bodyParas(xml);
    s.check(!!find(paras, ITEM) && !numPr(find(paras, ITEM)), "the item text is kept and its marker is gone");
    s.check(!!find(paras, P1) && numPr(find(paras, P1))?.lvl === "0", `the first item is still in the bullet list (${show(numPr(find(paras, P1)))})`);
    await verified(s, abs);
    await s.shot();
  });
}

const LFILE = "desk/Cac danh sach.docx";
/** The list items of `word-lists-docx`, after a plain title and before a plain last paragraph. */
const ITEMS = ["Mục chấm một", "Mục chấm cấp hai", "Mục chấm cấp ba", "Bước một của quy trình", "Bước con", "Bước hai", "Kiểu một", "Kiểu hai", "Ghi đè một", "Ghi đè hai", "Bắt đầu lại"];
/** Their labels: bullets on three levels, decimal 1. / 1.1., the ListNumber style going on with
 * list 2, a start override at 5 and a restart at 1. */
const LABELS = ["", "•", "o", "▪", "1.", "1.1.", "2.", "3.", "4.", "5.", "6.", "1.", ""];

const undo = async () => (await wordKey("z", { meta: true }), settled());
const redo = async () => (await wordKey("z", { meta: true, shift: true }), settled());
const show2 = (ls: string[]) => ls.map((l) => l || "–").join(" ");
const endOf = (t: string) => clickText(paraIndex(t), Array.from(t).length);

/** Waits for the painted labels to read `want`; checks it. */
async function labelsAre(s: StepContext, want: string[], what: string) {
  const got = await waitFor(() => (allLabels().join("|") === want.join("|") ? allLabels() : null), what, 10_000).catch(() => allLabels());
  s.check(got.join("|") === want.join("|"), `${what}: labels ${show2(got)} (want ${show2(want)})`);
}

/** Types `text` at the caret and checks that the item's label stays painted, before the layout's answer and with it. */
async function typeKeeping(app: LayoutCalls, s: StepContext, item: string, text: string) {
  const box = labelBox(paraIndex(item));
  s.check(!!box, `"${item}" has a painted label (${box?.text ?? "none"})`);
  await withPagesHeld(app.layoutCommands, async () => {
    const t0 = performance.now();
    await typeText(text);
    const kept = (when: string, now: boolean | null) => s.check(now === true, `the label ${box?.text} stays painted while the typed text waits for its new page, ${when}${now === null ? ": nothing was drawn to judge" : ""}`);
    const seen = () => box && patchKeeps(box);
    kept("right after the keys", seen());
    kept("once the layout has answered for the text", (await typedAnswered(t0, undefined, app.typedCommand)) ? seen() : null);
  });
  await settled();
}

/** Waits until what was typed is written and its layout painted (no typing patch left), so a
 * click lands on the new layout. */
async function settled() {
  await wordIdle();
  await waitFor(() => !wordView().el.querySelector('svg[data-patch="true"]'), "the typed text laid out", 10_000).catch(() => null);
}

/** Text edits inside list items keep every label and number (W-list-fix), on `word-lists-docx`. */
async function edits(h: Harness, app: LayoutCalls) {
  let abs = "";
  const opened = await h.step("w3l-8", "List labels painted", "A file with bullets on three levels, multi-level numbering, numbering from a paragraph style, a start override and a restart shows each label.", async (s) => {
    const p = await projectWith(h, "Word List Edits QA", [["word-lists-docx", LFILE]]);
    abs = p.abs(LFILE);
    await openFromTree(LFILE);
    await wordReady();
    await labelsAre(s, LABELS, "the labels as Word numbers them");
    await s.shot();
  });
  const rest: Array<[string, string]> = [["w3l-9", "Typing keeps the label"], ["w3l-10", "Deleting keeps the label"], ["w3l-11", "Enter splits an item"], ["w3l-12", "Enter on a styled item, then on the empty one"], ["w3l-13", "Backspace at the start, then a join"], ["w3l-14", "Delete joins the next item"], ["w3l-15", "Bold and paste keep the label"]];
  if (!opened) {
    for (const [id, short] of rest) h.skip(id, short, "", "skipped: step w3l-8 failed");
    return;
  }

  await h.step("w3l-9", "Typing keeps the label", "Typing inside a bullet item and a styled numbered item keeps their labels, while the text waits for its layout and after it; the file keeps their lists.", async (s) => {
    await clickText(paraIndex(ITEMS[1]), 3);
    await typeKeeping(app, s, ITEMS[1], "XY");
    await clickText(paraIndex(ITEMS[6]), 4);
    await typeKeeping(app, s, ITEMS[6], "Z");
    await settled();
    const { paras } = await fileShows(abs, (ps) => !!find(ps, "MụcXY") && !!find(ps, "KiểuZ"), "the typed text written", 12_000);
    s.check(show(numPr(find(paras, "MụcXY"))) === "numId 1 level 1", `the bullet item keeps its list (${show(numPr(find(paras, "MụcXY")))})`);
    s.check(!numPr(find(paras, "KiểuZ")) && pPrAttr(find(paras, "KiểuZ")!.el, "pStyle", "val") === "ListNumber", "the styled item keeps its style and no direct list");
    await labelsAre(s, LABELS, "after typing");
    await verified(s, abs);
    await s.shot();
  });

  await h.step("w3l-10", "Deleting keeps the label", "Backspace inside items takes the typed letters out; deleting all of an item's text leaves an empty item with its number, and typing in it keeps the number.", async (s) => {
    await wordKey("Backspace");
    await settled();
    await clickText(paraIndex("MụcXY"), 5);
    await wordKey("Backspace");
    await wordKey("Backspace");
    await settled();
    await fileShows(abs, (ps) => !!find(ps, ITEMS[1]) && !!find(ps, ITEMS[6]), "the letters deleted", 12_000);
    await labelsAre(s, LABELS, "after Backspace inside");
    const last = ITEMS[10];
    await clickText(paraIndex(last), 0);
    await clickText(paraIndex(last), Array.from(last).length, true);
    await wordKey("Backspace");
    await settled();
    await fileShows(abs, (ps) => !find(ps, last), "the item emptied", 12_000);
    await labelsAre(s, LABELS, "the empty item keeps its number");
    await typeText("Lại");
    await settled();
    await fileShows(abs, (ps) => !!find(ps, "Lại"), "the new text written", 12_000);
    await labelsAre(s, LABELS, "typing in the empty item");
    await verified(s, abs);
  });

  const split = ["", "•", "o", "▪", "1.", "2.", "2.1.", "3.", "4.", "5.", "5.", "6.", "1.", ""];
  await h.step("w3l-11", "Enter splits an item", "Enter inside a numbered item makes two items of its list: the items after it count on (2.1., 3., the styled items 4. and 5.). Undo joins them back, redo splits again.", async (s) => {
    await clickText(paraIndex(ITEMS[3]), 8);
    await wordKey("Enter");
    await settled();
    const { paras } = await fileShows(abs, (ps) => !!find(ps, " của quy trình"), "the split written", 12_000);
    s.check(show(numPr(find(paras, " của quy trình"))) === "numId 2 level 0", `the new item is in list 2 at level 0 (${show(numPr(find(paras, " của quy trình")))})`);
    await labelsAre(s, split, "after Enter");
    await undo();
    await fileShows(abs, (ps) => !!find(ps, ITEMS[3]), "the split undone", 12_000);
    await labelsAre(s, LABELS, "after undo");
    await redo();
    await fileShows(abs, (ps) => !!find(ps, " của quy trình"), "the split redone", 12_000);
    await labelsAre(s, split, "after redo");
    await undo();
    await fileShows(abs, (ps) => !!find(ps, ITEMS[3]), "the split undone again", 12_000);
    await labelsAre(s, LABELS, "after the second undo");
    await verified(s, abs);
    await s.shot();
  });

  await h.step("w3l-12", "Enter on a styled item, then on the empty one", "Enter at the end of a styled item adds an empty item of the style numbered 5.; Enter on it ends the list there and the items below keep their numbers. Two undos give the items back.", async (s) => {
    await endOf(ITEMS[7]);
    await wordKey("Enter");
    await settled();
    const at = () => paraIndex(ITEMS[7]) + 1;
    const { paras } = await fileShows(abs, (ps) => { const i = ps.findIndex((p) => p.text === ITEMS[7]); return i >= 0 && ps[i + 1]?.text === ""; }, "an empty item", 12_000);
    const i = paras.findIndex((p) => p.text === ITEMS[7]);
    s.check(pPrAttr(paras[i + 1].el, "pStyle", "val") === "ListNumber", "the empty item has the list style");
    await waitFor(() => labelBox(at())?.text === "5.", "the empty item numbered", 8000).catch(() => null);
    s.check(labelBox(at())?.text === "5.", `the empty item shows 5. (${labelBox(at())?.text ?? "none"})`);
    await wordKey("Enter");
    await settled();
    await waitFor(() => drawnWithoutLabel(at()), "the empty item out of the list", 10_000).catch(() => null);
    s.check(drawnWithoutLabel(at()), "Enter on the empty item takes its number off");
    s.check(labelBox(paraIndex(ITEMS[8]))?.text === "5.", "the start override below still reads 5.");
    await undo();
    await undo();
    await fileShows(abs, (ps) => { const k = ps.findIndex((p) => p.text === ITEMS[7]); return k >= 0 && ps[k + 1]?.text === ITEMS[8]; }, "both undone", 12_000);
    await labelsAre(s, LABELS, "after two undos");
    await verified(s, abs);
  });

  await h.step("w3l-13", "Backspace at the start, then a join", "Backspace at an item's start takes its number off and the items after it count on without it; a second Backspace joins it to the item above, which keeps its label. Undo gives each state back byte for byte.", async (s) => {
    const before = await fileBytes(abs);
    await clickText(paraIndex(ITEMS[5]), 0);
    await wordKey("Backspace");
    await waitFor(async () => !sameBytes(await fileBytes(abs), before), "the marker removal written", 10_000);
    await settled();
    const off = ["", "•", "o", "▪", "1.", "1.1.", "", "2.", "3.", "5.", "6.", "1.", ""];
    await labelsAre(s, off, "the number off");
    const noMarker = await fileBytes(abs);
    await wordKey("Backspace");
    await settled();
    await fileShows(abs, (ps) => !!find(ps, ITEMS[4] + ITEMS[5]), "the join written", 12_000);
    await labelsAre(s, ["", "•", "o", "▪", "1.", "1.1.", "2.", "3.", "5.", "6.", "1.", ""], "after the join");
    await undo();
    const back = await waitFor(async () => (sameBytes(await fileBytes(abs), noMarker) ? true : null), "the join undone byte for byte", 12_000).catch(() => false);
    s.check(back, "undo of the join gives the file without the marker back, byte for byte");
    await labelsAre(s, off, "after undoing the join");
    await undo();
    const orig = await waitFor(async () => (sameBytes(await fileBytes(abs), before) ? true : null), "the marker back byte for byte", 12_000).catch(() => false);
    s.check(orig, "undo of the marker removal gives the file back, byte for byte");
    await labelsAre(s, LABELS, "after both undos");
    await verified(s, abs);
    await s.shot();
  });

  await h.step("w3l-14", "Delete joins the next item", "Delete at the end of a bullet item joins the next item into it: the joined item keeps its bullet and the item below its own. Undo gives the file back byte for byte.", async (s) => {
    const before = await fileBytes(abs);
    await endOf(ITEMS[0]);
    await wordKey("Delete");
    await settled();
    await fileShows(abs, (ps) => !!find(ps, ITEMS[0] + ITEMS[1]), "the join written", 12_000);
    await labelsAre(s, ["", "•", "▪", "1.", "1.1.", "2.", "3.", "4.", "5.", "6.", "1.", ""], "after Delete");
    await undo();
    const back = await waitFor(async () => (sameBytes(await fileBytes(abs), before) ? true : null), "the join undone", 12_000).catch(() => false);
    s.check(back, "undo gives the file back, byte for byte");
    await labelsAre(s, LABELS, "after undo");
  });

  await h.step("w3l-15", "Bold and paste keep the label", "Bold on a word of a numbered item and text pasted at an item's end keep every label; undo of the bold gives the file back byte for byte.", async (s) => {
    const before = await fileBytes(abs);
    await clickText(paraIndex(ITEMS[8]), 0);
    await clickText(paraIndex(ITEMS[8]), 6, true);
    await pressControl("bold");
    await settled();
    const { paras } = await fileShows(abs, (ps) => runs(find(ps, ITEMS[8])!.el, "b").some((r) => r.on), "the bold written", 12_000);
    s.check(show(numPr(find(paras, ITEMS[8]))) === "numId 3 level 0", "the item keeps its list");
    await labelsAre(s, LABELS, "after bold");
    await undo();
    const back = await waitFor(async () => (sameBytes(await fileBytes(abs), before) ? true : null), "the bold undone", 12_000).catch(() => false);
    s.check(back, "undo of the bold gives the file back, byte for byte");
    await endOf(ITEMS[9]);
    const input = await testId("word-type-input", wordView().el, 5000);
    const data = new DataTransfer();
    data.setData("text/plain", " dán");
    input.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
    await settled();
    await fileShows(abs, (ps) => !!find(ps, ITEMS[9] + " dán"), "the paste written", 12_000);
    await labelsAre(s, LABELS, "after paste");
    await verified(s, abs);
    await s.shot();
  });
}

export const wordLists = (app: LayoutCalls): Scenario => ({
  ref: "w3-lists",
  title: "Word lists and list levels",
  async run(h: Harness) {
    traceIpc();
    await basics(h);
    await edits(h, app);
  },
});

export default wordLists(LAYOUT_CALLS);
