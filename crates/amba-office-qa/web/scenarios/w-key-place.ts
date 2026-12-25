/**
 * A key belongs to the place the caret had when it was pressed, also while the pages of the write
 * before it are still to come: typing, undo, a paste, a new header, a picture, a new table, a
 * list marker and Tab in a table, each followed at once by a click or a letter. And it stays there when
 * a tracked change chosen before is read only then.
 *
 * The new pages are kept back (`withPagesHeld`) until the keys and clicks of a step are done, so
 * every step acts on the old pages whatever the machine's speed. Only what is there in the end is
 * judged: the file on the disk, the caret, and that no text waits to be saved.
 */
import { byTestId, click, frames, testId, waitFor } from "../dom";
import { closeAll, officeVerify, openFromTree, projectWith } from "../files";
import { pickControl, pressControl } from "../grid";
import type { Harness, StepContext } from "../harness";
import { hostCan, type QaFixture } from "../host";
import { withPagesHeld } from "../pagesHeld";
import type { Scenario } from "../scenario";
import { bodyParas, clickText, documentXml, paraIndex, paraText, placePoint, storyOf, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import { fireChar, fireKey } from "../wordFeel";
import { parasOf, partParas, pasteClip, reveal, settled } from "../wordHunt";

export interface KeyPlaceApp {
  /** The commands that lay a document out: their answers are kept back. */
  layoutCommands: readonly string[];
  /** The commands that read one page of it. */
  pageCommands: readonly string[];
}

const P1 = "Đoạn một của bài kiểm tra.";
const P2 = "Đoạn hai nối vào đây.";
const P3 = "Đoạn ba có chữ đậm.";
const LIST_KEPT = "Mục chấm một";
const LIST_LEFT = "Bước hai";
const PNG = "desk/wide.png";
const HEADER_PART = "word/header1.xml";
const HEADER = "Đầu trang";
const PLAIN = "Văn bản gốc không thay đổi.";
const CHANGED = "Cuối cùng Bình thêm câu này.";
const CHANGE = "Bình thêm câu này";
const W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const STEPS: Array<[id: string, short: string]> = [
  ["wp-1", "Type, click another paragraph, type"],
  ["wp-2", "Undo, type, select a word elsewhere"],
  ["wp-3", "Paste several lines, click elsewhere, type"],
  ["wp-4", "A new header and its first letters"],
  ["wp-5", "Undo a picture beside another blank paragraph"],
  ["wp-6", "A new table between blank lines"],
  ["wp-7", "Backspace on a list item, click another item"],
  ["wp-8", "Enter in a table cell, Tab, a letter"],
  ["wp-9", "Choose a change on a page not read, click elsewhere, type"],
];
/** When the next action comes: right behind the first, or once that is in the file. */
const MOMENTS = [["at once", false], ["after the write", true]] as const;

const nfc = (s: string) => s.normalize("NFC");
const len = (s: string) => Array.from(s).length;
/** `s` with `added` at character `at`. */
const withText = (s: string, at: number, added: string) => Array.from(s).slice(0, at).join("") + added + Array.from(s).slice(at).join("");
const show = (paras: string[]) => paras.map((t) => t || "∅").join(" | ");
/** The document named `name` of a step. */
const file = (name: string) => `desk/${name}.docx`;

const docs = (id: string, kind: string, ...names: string[]): QaFixture[] => names.map((n) => [kind, file(n), [id]]);

/** Everything in the body in document order, the cells of its tables included. */
const bodyOf = async (abs: string) => parasOf(await documentXml(abs));
const pictureIn = async (abs: string) => (await documentXml(abs)).includes("<w:drawing");
const tablesIn = async (abs: string) => ((await documentXml(abs)).match(/<w:tbl>/g) ?? []).length;

/** The text of the first cell of the body's first table. */
function firstCell(xml: string): string | null {
  const cell = new DOMParser().parseFromString(xml, "application/xml").getElementsByTagNameNS(W, "tbl")[0]?.getElementsByTagNameNS(W, "tc")[0];
  return cell ? Array.from(cell.getElementsByTagNameNS(W, "t")).map((t) => t.textContent ?? "").join("") : null;
}

/** The paragraphs of each cell of the body's tables. */
const cellsIn = (xml: string) =>
  Array.from(new DOMParser().parseFromString(xml, "application/xml").getElementsByTagNameNS(W, "tc")).map((c) =>
    Array.from(c.getElementsByTagNameNS(W, "p")).map((x) => Array.from(x.getElementsByTagNameNS(W, "t")).map((t) => t.textContent ?? "").join("")).join(" / "),
  );

/** A click, all in one go, at a point found before: nothing can come between it and the key before. */
function clickPoint(p: { page: number; x: number; y: number }, times = 1) {
  const page = wordView().el.querySelector<HTMLElement>(`.wpv-page[data-page="${p.page}"]`)!;
  const init = { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 0, buttons: 1, pointerId: 1, pointerType: "mouse", isPrimary: true };
  for (let i = 0; i < times; i++) {
    page.dispatchEvent(new PointerEvent("pointerdown", init));
    window.dispatchEvent(new PointerEvent("pointerup", { ...init, buttons: 0 }));
  }
}

const caret = () => wordView().probe.caret();
const caretIs = (paragraph: number, offset: number) => waitFor(() => caret()?.paragraph === paragraph && caret()?.offset === offset, `the caret at ${paragraph}:${offset}`, 10_000);

async function open(path: string) {
  await closeAll();
  await openFromTree(path);
  await wordReady();
  await waitFor(() => !wordView().layout.value?.partial, "the whole document laid out", 20_000);
  await wordIdle();
}

/** A click at a place, and the caret there. */
async function caretAt(paragraph: number, offset: number) {
  await clickText(paragraph, offset);
  await caretIs(paragraph, offset);
}

/** Waits until the body on the disk is `want`, then for whatever else may still be written, and judges the body that is there then. */
async function bodyIs(s: StepContext, what: string, abs: string, want: string[]) {
  const same = (now: string[]) => show(now) === show(want.map(nfc));
  await waitFor(async () => same(await bodyOf(abs)), "the letters in the file", 15_000).catch(() => null);
  await settled();
  const now = await bodyOf(abs);
  s.check(same(now), `${what}: the file: ${show(now)}`);
}

/** The caret in the end: behind `offset` characters of a paragraph that reads `text`. */
async function caretIn(s: StepContext, what: string, text: string, offset: number) {
  const there = () => {
    const c = caret();
    return !!c && nfc(paraText(c.paragraph)) === nfc(text) && c.offset === offset;
  };
  await waitFor(there, "the caret behind the last letter", 10_000).catch(() => null);
  const c = caret();
  s.check(there(), `${what}: the caret is ${c ? `in "${paraText(c.paragraph)}" at ${c.offset}` : "nowhere"}, expected "${text}" at ${offset}`);
}

/** No text waits in the bar, and the file is one that Office takes. */
async function sound(s: StepContext, what: string, abs: string) {
  s.check(!byTestId("word-held", wordView().el), `${what}: nothing is left to save`);
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `${what}: the Office verifier passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

/** Enter at the end of paragraph `text`: a blank one below it, the caret in it. */
async function blankBelow(abs: string, text: string) {
  const i = paraIndex(text);
  const before = (await bodyOf(abs)).length;
  await caretAt(i, len(text));
  await wordKey("Enter");
  await waitFor(async () => (await bodyOf(abs)).length === before + 1, "the blank paragraph in the file", 10_000);
  await settled();
  await caretIs(i + 1, 0);
}

export const wordKeyPlace = (app: KeyPlaceApp): Scenario => ({
  ref: "w-key-place",
  title: "What is typed goes where the caret was, also before the new pages are there",
  async run(h: Harness) {
    h.stepDeadlineMs = 120_000;
    const p = await projectWith(h, "Word key place QA", [
      ...docs("wp-1", "edit-docx", "Go nhanh", "Xuong dong nhanh", "Xuong dong roi bam"),
      ...docs("wp-2", "edit-docx", "Hoan tac 1", "Hoan tac 2"),
      ...docs("wp-3", "edit-docx", "Dan nhieu dong 1", "Dan nhieu dong 2"),
      ...docs("wp-4", "edit-docx", "Dau trang moi", "Dau trang roi bam"),
      ...docs("wp-5", "edit-docx", "Anh va dong trong"),
      ["pic-png-wide", PNG, ["wp-5"]],
      ...docs("wp-6", "edit-docx", "Bang va dong trong"),
      ...docs("wp-7", "word-lists-docx", "Danh sach"),
      ...docs("wp-8", "table-docx", "Tach o 1", "Tach o 2"),
      ...docs("wp-9", "review-docx", "Thay doi 1", "Thay doi 2"),
    ]);
    const held = (job: () => Promise<void>) => withPagesHeld(app.layoutCommands, job);

    await h.step(...STEPS[0], "A letter in the first paragraph, a click in the third in the same moment, a letter there: each letter is in its own paragraph. The same with an Enter in place of the first letter: once with the click in the same moment, where the page still shows the third paragraph, once when the Enter is drawn, a line further down.", async (s) => {
      const cut = [Array.from(P1).slice(0, 4).join(""), Array.from(P1).slice(4).join("")];
      for (const [what, name, shot, key, first, drawn] of [
        ["a letter", "Go nhanh", "letter", () => void fireChar("X"), [withText(P1, 4, "X")], false],
        ["an Enter", "Xuong dong nhanh", "enter", () => fireKey("Enter"), cut, false],
        ["an Enter that is drawn", "Xuong dong roi bam", "enter-drawn", () => fireKey("Enter"), cut, true],
      ] as Array<[string, string, string, () => void, string[], boolean]>) {
        await open(file(name));
        const abs = p.abs(file(name));
        const before = await bodyOf(abs);
        await caretAt(paraIndex(P1), 4);
        const third = await placePoint(paraIndex(P3), 4);
        const line = third.y - (await placePoint(paraIndex(P2), 4)).y;
        await held(async () => {
          key();
          // The click is where the third paragraph is seen: a line further down only once the Enter is drawn.
          if (drawn) {
            await waitFor(() => wordView().el.querySelectorAll('svg[data-patch="true"] text').length > 1, "the new line of the Enter drawn", 5000);
            await frames(2);
            third.y += line;
          }
          clickPoint(third);
          await frames(1);
          await typeText("Y");
        });
        const mine = withText(P3, 4, "Y");
        await bodyIs(s, what, abs, before.flatMap((t) => (t === nfc(P1) ? first : t === nfc(P3) ? [mine] : [t])));
        await caretIn(s, what, mine, 5);
        await sound(s, what, abs);
        await s.shot(shot);
      }
    });

    await h.step(...STEPS[1], "A letter typed in the second paragraph is undone with the caret in the third; a letter follows and a word of the first paragraph is double-clicked in the same moment. The new letter is where the undone one was, and the word stays selected. Once with the letter right behind the undo, once when the undo is in the file but its pages are not there.", async (s) => {
      for (const [n, [what, later]] of MOMENTS.entries()) {
        const path = file(`Hoan tac ${n + 1}`);
        await open(path);
        const abs = p.abs(path);
        const before = await bodyOf(abs);
        await caretAt(paraIndex(P2), 4);
        await typeText("A");
        await waitFor(async () => (await bodyOf(abs)).includes(nfc(withText(P2, 4, "A"))), "the letter to undo in the file", 10_000);
        await settled();
        await caretAt(paraIndex(P3), 2);
        const word = await placePoint(paraIndex(P1), 6);
        await held(async () => {
          fireKey("z", { meta: true });
          if (later) await waitFor(async () => (await bodyOf(abs)).includes(nfc(P2)), "the undo in the file", 10_000);
          fireChar("X");
          clickPoint(word, 2);
          await frames(2);
        });
        await bodyIs(s, what, abs, before.map((t) => (t === nfc(P2) ? withText(P2, 4, "X") : t)));
        const chosen = wordView().probe.selection();
        const said = chosen ? `${chosen.from.paragraph}:${chosen.from.offset} to ${chosen.to.paragraph}:${chosen.to.offset}` : "nothing";
        const i = paraIndex(P1);
        s.check(!!chosen && chosen.from.paragraph === i && chosen.to.paragraph === i && Array.from(P1).slice(chosen.from.offset, chosen.to.offset).join("").trim() === "một", `${what}: "một" is selected (${said})`);
        await sound(s, what, abs);
        await s.shot(later ? "later" : "at-once");
      }
    });

    await h.step(...STEPS[2], "Three lines are pasted at the end of the first paragraph, then a click in the third paragraph and a letter: the letter is in that paragraph, two places further down by then. Once with the click right behind the paste, once when the paste is in the file but its pages are not there.", async (s) => {
      for (const [n, [what, later]] of MOMENTS.entries()) {
        const path = file(`Dan nhieu dong ${n + 1}`);
        await open(path);
        const abs = p.abs(path);
        const before = await bodyOf(abs);
        await caretAt(paraIndex(P1), len(P1));
        const third = await placePoint(paraIndex(P3), 4);
        await held(async () => {
          await pasteClip("Một\nHai\nBa");
          if (later) await waitFor(async () => (await bodyOf(abs)).includes("Ba"), "the paste in the file", 10_000);
          clickPoint(third);
          await frames(1);
          await typeText("Y");
        });
        const mine = withText(P3, 4, "Y");
        await bodyIs(s, what, abs, before.flatMap((t) => (t === nfc(P1) ? [`${P1}Một`, "Hai", "Ba"] : t === nfc(P3) ? [mine] : [t])));
        await caretIn(s, what, mine, 5);
        await sound(s, what, abs);
        await s.shot(later ? "later" : "at-once");
      }
    });

    await h.step(...STEPS[3], "The bar adds a header to a file without one, and its text is typed at once: all of it is in the header, the body is as it was. In a second file a paragraph is clicked right after the header was added, and a letter typed: the letter is in that paragraph, and the header is not opened.", async (s) => {
      const typed = file("Dau trang moi");
      await open(typed);
      const abs = p.abs(typed);
      const before = await bodyOf(abs);
      await caretAt(paraIndex(P2), 4);
      await held(async () => {
        await pickControl("headerFooter", "header");
        await typeText(HEADER);
      });
      await waitFor(async () => (await partParas(abs, HEADER_PART))?.join("|") === nfc(HEADER), "the header's text in the file", 15_000).catch(() => null);
      await bodyIs(s, "letters", abs, before);
      const header = await partParas(abs, HEADER_PART);
      s.check(header?.join("|") === nfc(HEADER), `letters: the header: ${header ? show(header) : "none"}`);
      await caretIn(s, "letters", HEADER, len(HEADER));
      s.check(storyOf(caret()?.paragraph ?? -1)?.part === HEADER_PART && wordView().stories.hfMode.value, "letters: the caret is in the open header");
      await sound(s, "letters", abs);
      await s.shot("letters");

      const clicked = file("Dau trang roi bam");
      await open(clicked);
      const abs2 = p.abs(clicked);
      await caretAt(paraIndex(P2), 4);
      const third = await placePoint(paraIndex(P3), 4);
      await held(async () => {
        await pickControl("headerFooter", "header");
        clickPoint(third);
        await frames(1);
        await typeText("Y");
      });
      const mine = withText(P3, 4, "Y");
      await waitFor(async () => (await partParas(abs2, HEADER_PART)) !== null, "the header in the file", 15_000);
      await bodyIs(s, "a click", abs2, before.map((t) => (t === nfc(P3) ? mine : t)));
      const empty = await partParas(abs2, HEADER_PART);
      s.check(empty?.join("") === "", `a click: the header is empty: ${empty ? show(empty) : "none"}`);
      await caretIn(s, "a click", mine, 5);
      s.check(!wordView().stories.hfMode.value, "a click: the header is not opened");
      await sound(s, "a click", abs2);
      await s.shot("click");
    });

    await h.step(...STEPS[4], "A picture is put on a blank line; the file has another blank line further down. With the caret elsewhere the picture is undone and a letter typed at once: the letter is on the line the picture was on.", async (s) => {
      const path = file("Anh va dong trong");
      await open(path);
      const abs = p.abs(path);
      await blankBelow(abs, P2);
      await blankBelow(abs, P1);
      const before = await bodyOf(abs);
      const line = paraIndex(P1) + 1;
      s.must(before[line] === "" && before[line + 2] === "", `two blank lines: ${show(before)}`);
      await hostCan("pickPicture")(PNG, () => pressControl("insertImage"));
      await waitFor(() => pictureIn(abs), "the picture in the file", 15_000);
      await settled();
      await waitFor(() => wordView().layout.value?.fragments.some((f) => f.paragraph === line && f.objects?.length), "the picture on the page", 10_000);
      await caretAt(paraIndex(P3), 4);
      await held(async () => {
        fireKey("z", { meta: true });
        await typeText("X");
      });
      await bodyIs(s, "undo", abs, before.map((t, i) => (i === line ? "X" : t)));
      s.check(!(await pictureIn(abs)), "the picture is gone");
      await caretIn(s, "undo", "X", 1);
      s.check(caret()?.paragraph === line, `the caret is on line ${caret()?.paragraph}, expected ${line}`);
      await sound(s, "undo", abs);
    });

    await h.step(...STEPS[5], "A 2 × 2 table is put on the first of two blank lines, and three letters are typed at once: they are together, in the table's first cell or on the line where the caret stood, and no text waits to be saved.", async (s) => {
      const path = file("Bang va dong trong");
      await open(path);
      const abs = p.abs(path);
      await blankBelow(abs, P1);
      await blankBelow(abs, P1);
      const before = await bodyOf(abs);
      const line = paraIndex(P1) + 1;
      s.must(before[line] === "" && before[line + 1] === "", `two blank lines: ${show(before)}`);
      const tables = await tablesIn(abs);
      await pressControl("insertTable");
      const pick = await testId("fb-grid-2x2", document, 5000);
      await held(async () => {
        click(pick);
        await typeText("abc");
      });
      await waitFor(async () => (await bodyOf(abs)).includes("abc"), "the letters in the file", 15_000).catch(() => null);
      await settled();
      const xml = await documentXml(abs);
      const now = parasOf(xml);
      s.check((await tablesIn(abs)) === tables + 1, "the file has the new table");
      // Four blank cells more, and nothing else but the letters.
      const want = [...before.slice(0, line), "", "", "", "", ...before.slice(line)];
      s.check(show(now.map((t) => (t === "abc" ? "" : t))) === show(want), `the file: ${show(now)}`);
      const inCell = firstCell(xml) === "abc";
      const onLine = bodyParas(xml).slice(line, line + 2).some((x) => x.text === "abc");
      s.check(now.filter((t) => t === "abc").length === 1 && (inCell || onLine), `the letters are ${inCell ? "in the first cell" : onLine ? "on the caret's line" : "in neither place"}`);
      await caretIn(s, "letters", "abc", 3);
      await sound(s, "letters", abs);
    });

    await h.step(...STEPS[6], "Backspace at the start of a list item takes its marker away; another item is clicked in the same moment and a letter typed. Only the first item has lost its marker, and the letter is in the clicked one.", async (s) => {
      const path = file("Danh sach");
      await open(path);
      const abs = p.abs(path);
      /** The list and level each paragraph names itself; "" for none. */
      const lists = async () =>
        bodyParas(await documentXml(abs)).map(({ xml }) => {
          const id = /<w:numId [^>]*w:val="(\d+)"/.exec(xml)?.[1] ?? "0";
          return id === "0" ? "" : `${id}/${/<w:ilvl [^>]*w:val="(\d+)"/.exec(xml)?.[1] ?? "0"}`;
        });
      const before = await bodyOf(abs);
      const marks = await lists();
      const left = paraIndex(LIST_LEFT);
      const kept = paraIndex(LIST_KEPT);
      s.must(!!marks[left] && !!marks[kept], `both are list items (${marks[left]}, ${marks[kept]})`);
      await caretAt(left, 0);
      // Backspace takes the marker only once the bar knows the caret is in a list.
      await waitFor(() => ["bullets", "numbering"].some((id) => byTestId(`fb-${id}`, wordView().el)?.getAttribute("aria-pressed") === "true"), "the bar showing the list", 8000);
      const other = await placePoint(kept, 3);
      await held(async () => {
        fireKey("Backspace");
        clickPoint(other);
        await frames(1);
        await typeText("Y");
      });
      const mine = withText(LIST_KEPT, 3, "Y");
      await waitFor(async () => !(await lists())[left], "the marker taken away in the file", 15_000).catch(() => null);
      await bodyIs(s, "list", abs, before.map((t) => (t === nfc(LIST_KEPT) ? mine : t)));
      const now = await lists();
      s.check(now.join() === marks.map((m, i) => (i === left ? "" : m)).join(), `the lists: ${now.map((m) => m || "∅").join(" ")}`);
      await caretIn(s, "list", mine, 4);
      await sound(s, "list", abs);
    });

    await h.step(...STEPS[7], "In the middle of a cell's text Enter, Tab and a letter are pressed in the same moment: both halves stay in their cell, and the letter replaces the text of the next cell, which Tab had selected. The same with a letter before and after the Enter.", async (s) => {
      for (const [what, name, typed, first] of [
        ["Enter", "Tach o 1", "", ["R2", "C1"]],
        ["letters and Enter", "Tach o 2", "q", ["R2q", "qC1"]],
      ] as Array<[string, string, string, string[]]>) {
        await open(file(name));
        const abs = p.abs(file(name));
        const before = await bodyOf(abs);
        s.must(["R2C1", "R2C2"].every((t) => before.includes(t)), `${what}: both cells are there: ${show(before)}`);
        await caretAt(paraIndex("R2C1"), 2);
        await held(async () => {
          if (typed) fireChar(typed);
          fireKey("Enter");
          if (typed) fireChar(typed);
          fireKey("Tab");
          await typeText("Y");
        });
        await bodyIs(s, what, abs, before.flatMap((t) => (t === "R2C1" ? first : t === "R2C2" ? ["Y"] : [t])));
        const cells = cellsIn(await documentXml(abs));
        s.check(cells.includes(first.join(" / ")) && cells[cells.indexOf(first.join(" / ")) + 1] === "Y", `${what}: both halves are in one cell and the letter is in the next: ${cells.join(" | ")}`);
        await caretIn(s, what, "Y", 1);
        await sound(s, what, abs);
        await s.shot(typed ? "letters" : "enter");
      }
    });

    await h.step(...STEPS[8], "A tracked change on a page that is not read yet is chosen in the review list, and a paragraph on the first page is clicked while that page is kept back. A letter is typed before the page comes and one after it, in a second file only the one after it: the letters are where the click was, and the change's text is as it was.", async (s) => {
      for (const [n, before] of ["X", ""].entries()) {
        const what = before ? "a letter before and after" : "a letter after";
        const path = file(`Thay doi ${n + 1}`);
        await open(path);
        const abs = p.abs(path);
        // The change goes three pages down, so nothing has read its page when the file is opened again.
        // The breaks go behind the first paragraph: one with tracked changes takes none.
        await caretAt(paraIndex(PLAIN), len(PLAIN));
        for (let i = 1; i <= 3; i++) {
          await wordKey("Enter", { meta: true });
          await waitFor(async () => ((await documentXml(abs)).match(/w:type="page"/g) ?? []).length === i, "the page break in the file", 10_000);
          await settled();
        }
        await open(path);
        const page = wordView().layout.value?.fragments.find((f) => f.paragraph === paraIndex(CHANGED))?.page ?? 0;
        s.must(page >= 3 && !wordView().textOf(page), `${what}: the change is on page ${page + 1}, which is not read`);
        const was = await bodyOf(abs);
        if (!byTestId("word-review-pane")) click(await testId("word-review-toggle"));
        const items = () => Array.from(document.querySelectorAll<HTMLElement>('[data-testid="word-review-item"]'));
        const item = await waitFor(() => items().find((e) => nfc(e.textContent ?? "").includes(nfc(CHANGE))) ?? null, "the change in the review list", 8000);
        await withPagesHeld(app.pageCommands, async () => {
          click(item);
          await frames(2);
          await reveal(paraIndex(PLAIN));
          await caretAt(paraIndex(PLAIN), 4);
          if (before) await typeText(before);
          s.check(!wordView().textOf(page), `${what}: the page of the change is still kept back`);
        });
        await waitFor(() => !!wordView().textOf(page), "the page of the change", 15_000);
        await settled();
        const mine = withText(PLAIN, 4, `${before}Y`);
        s.check(!wordView().selection.range.value, `${what}: nothing is selected once the page is there`);
        await typeText("Y");
        await bodyIs(s, what, abs, was.map((t) => (t === nfc(PLAIN) ? mine : t)));
        s.check(nfc(await documentXml(abs)).includes(nfc(CHANGE)), `${what}: the change's text is in the file`);
        await caretIn(s, what, mine, 5 + len(before));
        await sound(s, what, abs);
        await s.shot(before ? "both" : "after");
      }
    });
  },
});
