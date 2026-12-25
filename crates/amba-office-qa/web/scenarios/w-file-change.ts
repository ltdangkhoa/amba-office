/**
 * Another file is opened while something of the one before it is still to be written: typed text, a
 * slide's text, speaker notes, a text the file refused, an accepted change. What was typed is in the
 * file it was typed in, or is offered; the other file comes, and a locked one takes no key.
 *
 * An app may show the other file in a tab of its own, or in the viewer that is there. Both are done:
 * from the file tree, and in one viewer that is given another file (`oneView`).
 *
 * The last step merges a table cell that holds nothing but a picture with the cell beside it.
 *
 * What is judged is read from the files on the disk; the screen says only which file is shown.
 */
import type { PptxSlideLayout } from "amba-office-vue/slides";
import { byTestId, click, frames, sleep, waitFor } from "../dom";
import { closeAll, closeFile, count, fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipNames } from "../files";
import { pickControl, pressControl } from "../grid";
import type { Harness, StepContext } from "../harness";
import { hostCan, type QaDocument, type QaFixture } from "../host";
import { withPagesHeld } from "../pagesHeld";
import type { Scenario } from "../scenario";
import { fileSlides, inView, stripShows, viewer, viewTestId } from "../slides";
import { clickText, documentXml, layoutVersion, paraIndex, paragraphs, placePoint, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import { fireChar } from "../wordFeel";
import { parasOf, settled } from "../wordHunt";
import type { OtherWriter } from "./w-keep-text";

/** A viewer of the app that is given one file after the other. */
export interface OneView {
  /** Shows another file in it, as its host does: at once. */
  show(path: string): void;
  close(): void;
}

export interface FileChangeApp {
  other: Pick<OtherWriter, "setText" | "keptNotice">;
  /** Puts the app's own viewer over the page, with a file in it. */
  oneView(kind: "word" | "slides", file: QaDocument): OneView;
  /** The command that writes a paragraph, and the one that accepts a tracked change. */
  editCommand: string;
  reviewCommand: string;
}

const P1 = "Đoạn một của bài kiểm tra.";
const P2 = "Đoạn hai nối vào đây.";
const P3 = "Đoạn ba có chữ đậm.";
const THEIRS = "Dòng của người khác.";
/** How the locked document begins, and the document with tracked changes. */
const LOCKED_P = "Đoạn đầu trước bảng.";
const REVIEW_P = "Văn bản gốc không thay đổi.";
const TITLE = "Slide QA số 1";
const LOCKED_DOC = "sources/Van ban khoa.docx";
const LOCKED_DECK = "sources/Bai chieu khoa.pptx";
const PNG = "desk/wide.png";
/** The slides of the deck typed in, and of the locked one. */
const [MINE, LOCKED] = [6, 3];
/** Longer than the pause after which anything typed is saved. */
const PAUSE_MS = 1500;
const W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const WAYS = ["tab", "view"] as const;
type Way = (typeof WAYS)[number];
const SAID: Record<Way, string> = { tab: "from the tree", view: "in one viewer" };

const STEPS: Array<[id: string, short: string]> = [
  ["fc-1", "Type in Word, open a locked file at once"],
  ["fc-2", "Type on a slide, open a locked deck at once"],
  ["fc-3", "Type notes, open a locked deck at once"],
  ["fc-4", "A refused text and more, then another file"],
  ["fc-5", "Accept a change, then another file"],
  ["fc-6", "Merge a cell that holds only a picture"],
];

const nfc = (s: string | null | undefined) => (s ?? "").normalize("NFC");
const len = (s: string) => Array.from(s).length;
const withText = (s: string, at: number, added: string) => nfc(Array.from(s).slice(0, at).join("") + added + Array.from(s).slice(at).join(""));
const show = (paras: string[]) => paras.map((t) => t || "∅").join(" | ");
const bodyOf = async (abs: string) => parasOf(await documentXml(abs));
const inWord = (id: string) => byTestId(id, wordView().el);

const docFile = (way: Way) => `desk/Go roi mo file ${way}.docx`;
const deckFile = (what: string, way: Way) => `desk/${what} roi mo file ${way}.pptx`;
const REFUSED = "desk/Chua luu duoc.docx";
const REVIEW = "desk/Nhan thay doi.docx";
const TABLE = "desk/Bang co anh.docx";

/** The document that begins with `start` is the one shown. */
const docShown = (start: string) => [...paragraphs().values()].some((t) => nfc(t).startsWith(nfc(start)));
const docComes = (start: string, timeout = 20_000) => waitFor(() => docShown(start), `the document "${start}" on the page`, timeout);

/** The cells of the first row of the body's first table. */
function firstRow(xml: string): Array<{ text: string; pictures: number }> {
  const row = new DOMParser().parseFromString(xml, "application/xml").getElementsByTagNameNS(W, "tbl")[0]?.getElementsByTagNameNS(W, "tr")[0];
  return Array.from(row?.getElementsByTagNameNS(W, "tc") ?? []).map((c) => ({
    text: Array.from(c.getElementsByTagNameNS(W, "t")).map((t) => t.textContent ?? "").join(""),
    pictures: c.getElementsByTagNameNS(W, "drawing").length,
  }));
}

function pointer(type: string, x: number, y: number, target: EventTarget) {
  const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") ? 1 : 0, pointerId: 1, pointerType: "mouse", isPrimary: true };
  target.dispatchEvent(new (type.startsWith("pointer") ? PointerEvent : MouseEvent)(type, init));
}

/** A click on a page of the document, in one go. */
function clickPoint(p: { page: number; x: number; y: number }) {
  pointer("pointerdown", p.x, p.y, wordView().el.querySelector<HTMLElement>(`.wpv-page[data-page="${p.page}"]`)!);
  pointer("pointerup", p.x, p.y, window);
}

/** Puts `text` into a field as typing does. */
function fill(el: HTMLTextAreaElement, text: string) {
  el.focus();
  el.value = text;
  el.setSelectionRange(text.length, text.length);
  el.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: text.slice(-1) }));
}

async function verify(s: StepContext, what: string, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `${what}: the Office verifier passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

export const wordFileChange = (app: FileChangeApp): Scenario => ({
  ref: "w-file-change",
  title: "Another file is opened while the last one is still to be written",
  async run(h: Harness) {
    h.stepDeadlineMs = 120_000;
    const decks = (step: string, what: string): QaFixture[] => WAYS.map((way) => ["deck-pptx", deckFile(what, way), [step]]);
    const p = await projectWith(h, "File change QA", [
      ...WAYS.map((way): QaFixture => ["edit-docx", docFile(way), ["fc-1"]]),
      ["table-docx", LOCKED_DOC, ["fc-1", "fc-4", "fc-5"]],
      ...decks("fc-2", "Chu"),
      ...decks("fc-3", "Ghi chu"),
      ["deck43-pptx", LOCKED_DECK, ["fc-2", "fc-3"]],
      ["edit-docx", REFUSED, ["fc-4"]],
      ["review-docx", REVIEW, ["fc-5"]],
      ["table-docx", TABLE, ["fc-6"]],
      ["pic-png-wide", PNG, ["fc-6"]],
    ]);
    const doc = (path: string): QaDocument => ({ projectId: p.project.id, path });
    const layout = (path: string) => hostCan("slideLayout")(doc(path)) as Promise<PptxSlideLayout>;

    /** Runs `job` with `first` open; `next` opens `second`, in the way asked for. */
    async function opened(way: Way, kind: "word" | "slides", first: string, second: string, ready: () => Promise<unknown>, job: (next: () => Promise<void>) => Promise<void>) {
      await closeAll();
      if (way === "view") {
        const view = app.oneView(kind, doc(first));
        try {
          await ready();
          await job(async () => view.show(second));
        } finally {
          view.close();
          await frames(2);
        }
        return;
      }
      // Its folder is open in the tree then: later one click opens it.
      await openFromTree(second);
      await closeFile(second);
      await openFromTree(first);
      await ready();
      await job(() => openFromTree(second));
    }

    const wordOpen = async (start: string) => {
      await wordReady();
      await docComes(start);
      await waitFor(() => !wordView().layout.value?.partial, "the whole document laid out", 20_000);
      await wordIdle();
    };

    /** A person types in the locked document shown: the file stays as it is. */
    async function takesNoKey(s: StepContext, what: string, before: Uint8Array) {
      await clickText(paraIndex(LOCKED_P), 3);
      await typeText("q");
      await wordKey("Backspace");
      await wordKey("Enter");
      await sleep(PAUSE_MS);
      s.check(!wordView().typing.session.value, `${what}: the locked document takes no text`);
      s.check(sameBytes(await fileBytes(p.abs(LOCKED_DOC)), before), `${what}: the locked file is as it was`);
    }

    await h.step(...STEPS[0], "A letter is typed in a document and a locked one opened in the same moment, once from the file tree and once in the same viewer: the letter is in the first file, the locked document is shown and takes no key.", async (s) => {
      for (const way of WAYS) {
        const what = SAID[way];
        const abs = p.abs(docFile(way));
        const [body, locked] = [await bodyOf(abs), await fileBytes(p.abs(LOCKED_DOC))];
        await opened(way, "word", docFile(way), LOCKED_DOC, () => wordOpen(P1), async (next) => {
          await clickText(paraIndex(P1), 4);
          const before = await fileBytes(abs);
          fireChar("X");
          await next();
          if (sameBytes(await fileBytes(abs), before)) s.note(`${what}: opened before the letter was in the file`);
          await docComes(LOCKED_P);
          const want = body.map((t) => (t === nfc(P1) ? withText(P1, 4, "X") : t));
          await waitFor(async () => show(await bodyOf(abs)) === show(want), "the letter in the file", 15_000).catch(() => null);
          await takesNoKey(s, what, locked);
          const now = await bodyOf(abs);
          s.check(show(now) === show(want), `${what}: the first file: ${show(now)}`);
          s.check(!app.other.keptNotice(), `${what}: nothing is said to be unsaved`);
          await verify(s, what, abs);
          await s.shot(way);
        });
      }
    });

    const box = () => inView("slide-typing-input") as HTMLTextAreaElement | null;
    const notes = () => inView("slides-notes-input") as HTMLTextAreaElement | null;

    /** Double-clicks the title of slide 1. */
    async function doubleClickTitle(path: string) {
      const l = await layout(path);
      const t = l.texts.find((x) => x.slide === 0 && x.shapePara === 0 && nfc(x.text).includes(nfc(TITLE)));
      if (!t) throw new Error(`no title "${TITLE}" on slide 1 of ${path}`);
      const main = await viewTestId("slides-main");
      const r = main.getBoundingClientRect();
      const k = r.width / l.width;
      const [x, y] = [r.left + (t.rect.x + Math.min(t.rect.w / 4, 40)) * k, r.top + (t.rect.y + t.rect.h / 2) * k];
      await sleep(600);
      for (let i = 0; i < 2; i++) {
        pointer("pointerdown", x, y, main);
        pointer("mousedown", x, y, main);
        pointer("pointerup", x, y, window);
        pointer("mouseup", x, y, main);
        pointer("click", x, y, main);
        await sleep(40);
      }
      pointer("dblclick", x, y, main);
    }

    const deckOpen = async (slides: number) => {
      await viewTestId("slides-thumbs", 20_000);
      await stripShows(slides, 20_000);
    };

    /** Types with `type` into a deck and opens the locked one in the same moment, in both ways. */
    async function deckSteps(s: StepContext, name: string, mine: string, type: (path: string) => Promise<void>, inFile: (path: string) => Promise<string>) {
      const locked = await fileBytes(p.abs(LOCKED_DECK));
      for (const way of WAYS) {
        const what = SAID[way];
        const path = deckFile(name, way);
        await opened(way, "slides", path, LOCKED_DECK, () => deckOpen(MINE), async (next) => {
          s.must(!(await inFile(path)).includes(mine), `${what}: the file does not have the text yet`);
          await type(path);
          await next();
          await deckOpen(LOCKED);
          await waitFor(async () => (await inFile(path)).includes(mine), "the text in the file", 15_000).catch(() => null);
          const now = await inFile(path);
          s.check(now.includes(mine), `${what}: the first file: "${now}"`);
          s.check(!notes() || notes()!.readOnly || notes()!.disabled, `${what}: the locked deck's notes take no key`);
          await doubleClickTitle(LOCKED_DECK);
          await sleep(PAUSE_MS);
          s.check(!box(), `${what}: the locked deck opens no text for typing`);
          s.check(sameBytes(await fileBytes(p.abs(LOCKED_DECK)), locked), `${what}: the locked file is as it was`);
          s.check(!app.other.keptNotice(), `${what}: nothing is said to be unsaved`);
          await verify(s, what, p.abs(path));
          await s.shot(way);
        });
        await waitFor(() => way === "tab" || !viewer(), "the viewer to go", 5000);
      }
    }

    await h.step(...STEPS[1], "The title of a slide is typed over and a locked deck opened in the same moment, from the tree and in the same viewer: the title is in the first file, the locked deck is shown and cannot be typed in.", (s) =>
      deckSteps(
        s,
        "Chu",
        nfc("Tiêu đề vừa gõ"),
        async (path) => {
          await doubleClickTitle(path);
          fill(await waitFor(box, "the typing box", 5000), "Tiêu đề vừa gõ");
        },
        async (path) => nfc((await fileSlides(p.abs(path)))[0].text),
      ),
    );

    await h.step(...STEPS[2], "Speaker notes are typed and a locked deck opened in the same moment, from the tree and in the same viewer: the notes are in the first file, and the locked deck keeps its own.", (s) =>
      deckSteps(
        s,
        "Ghi chu",
        nfc("Ghi chú vừa gõ"),
        async () => fill((await viewTestId("slides-notes-input")) as HTMLTextAreaElement, "Ghi chú vừa gõ"),
        async (path) => nfc((await layout(path)).slides[0].notes),
      ),
    );

    await h.step(...STEPS[3], "Somebody else changes the file while a letter is typed in the first paragraph, and more text is typed in the second before the refusal is there: the first text stands in the bar. Another file is opened in the same viewer: it comes, and a notice offers both texts. The file has only the other writer's.", async (s) => {
      const abs = p.abs(REFUSED);
      const body = await bodyOf(abs);
      s.check(!app.other.keptNotice(), "no such notice before");
      await opened("view", "word", REFUSED, LOCKED_DOC, () => wordOpen(P1), async (next) => {
        await clickText(paraIndex(P1), 4);
        const second = await placePoint(paraIndex(P2), 4);
        const theirs = app.other.setText(doc(REFUSED), paraIndex(P3), P3, THEIRS, layoutVersion());
        // The refusal is kept back, so the second text is typed before it.
        await withPagesHeld([app.editCommand], async () => {
          fireChar("X");
          await waitFor(async () => (await bodyOf(abs)).includes(nfc(THEIRS)), "the other writer's text in the file", 10_000);
          await sleep(200);
          clickPoint(second);
          await frames(1);
          await typeText("khác");
        });
        await theirs;
        const mine = withText(P1, 4, "X");
        await waitFor(() => inWord("word-held"), "the bar of a text that is not saved", 10_000);
        s.check(nfc(inWord("word-held-text")?.textContent).includes(mine), `the bar: "${nfc(inWord("word-held-text")?.textContent)}"`);
        await sleep(PAUSE_MS);
        const theirBody = show(body.map((t) => (t === nfc(P3) ? nfc(THEIRS) : t)));
        const before = await bodyOf(abs);
        s.check(show(before) === theirBody, `the file before: ${show(before)}`);
        await s.shot("bar");
        await next();
        await docComes(LOCKED_P);
        s.check(!inWord("word-held"), "the bar has gone with its file");
        const notice = await waitFor(app.other.keptNotice, "the notice with the texts", 10_000);
        const said = nfc(notice.textContent);
        s.check(said.includes(mine) && said.includes("khác"), `the notice offers both texts: "${said}"`);
        const now = await bodyOf(abs);
        s.check(show(now) === theirBody, `the file after: ${show(now)}`);
        await verify(s, "the file", abs);
        await s.shot("offered");
      });
    });

    await h.step(...STEPS[4], "A tracked change is accepted, and another file is opened in the same viewer while the answer to that write is kept back: the first document stays until it is there, then the other one comes. The file has the change accepted, and only that one.", async (s) => {
      const abs = p.abs(REVIEW);
      const locked = await fileBytes(p.abs(LOCKED_DOC));
      await opened("view", "word", REVIEW, LOCKED_DOC, () => wordOpen(REVIEW_P), async (next) => {
        const items = () => Array.from(wordView().el.querySelectorAll<HTMLElement>("[data-testid='word-review-item']"));
        if (!items().length) click(await waitFor(() => inWord("word-review-toggle"), "the review button", 10_000));
        // The words of the insertion itself, whatever the page's language.
        const item = await waitFor(() => items().find((e) => nfc(e.textContent).includes(nfc("chèn của An"))), "the insertion in the pane", 10_000);
        const accept = await waitFor(() => byTestId("word-review-item-accept", item), "its Accept button", 3000);
        await withPagesHeld([app.reviewCommand], async () => {
          click(accept);
          await waitFor(async () => !(await documentXml(abs)).includes('w:id="101"'), "the change accepted in the file", 10_000);
          await next();
          await sleep(PAUSE_MS);
          s.check(docShown(REVIEW_P) && !docShown(LOCKED_P), "the first document is shown while its write is not answered");
        });
        await docComes(LOCKED_P);
        await takesNoKey(s, "after it", locked);
        const xml = await documentXml(abs);
        s.check(!xml.includes('w:id="101"') && nfc(xml).includes(nfc("phần chèn của An")), "the insertion is accepted in the file");
        s.check(['w:id="102"', 'w:id="103"', 'w:id="104"'].every((id) => xml.includes(id)), "the other changes are still there");
        await verify(s, "the file", abs);
        await s.shot();
      });
    });

    await h.step(...STEPS[5], "The text of a cell is replaced by a picture, and that cell is merged with the one before it: the picture is still in the file and on the page. ⌘Z brings both cells back.", async (s) => {
      const abs = p.abs(TABLE);
      /** The columns each cell of the table's first row takes, and whether a picture is drawn in it. */
      const onPage = () => {
        const l = wordView().layout.value;
        const cells = l?.tables?.[0]?.cells.filter((c) => c.row === 0) ?? [];
        return cells.map((c) => `${c.colSpan}${l!.fragments.some((f) => f.paragraph >= c.first && f.paragraph <= c.last && f.objects?.length) ? "+picture" : ""}`).join(" ");
      };
      const inFile = async () => firstRow(await documentXml(abs)).map((c) => `${c.text || "∅"}${c.pictures ? "+picture" : ""}`).join(" ");
      await closeAll();
      await openFromTree(TABLE);
      await wordOpen(LOCKED_P);
      const cell = paraIndex("R1C2");
      await clickText(cell, len("R1C2"));
      for (let i = 0; i < len("R1C2"); i++) await wordKey("Backspace");
      await waitFor(async () => (await inFile()) === "R1C1 ∅ R1C3", "the cell emptied in the file", 10_000);
      await settled();
      await hostCan("pickPicture")(PNG, () => pressControl("insertImage"));
      await waitFor(async () => (await inFile()) === "R1C1 ∅+picture R1C3", "the picture alone in its cell in the file", 15_000);
      await settled();
      await waitFor(() => onPage() === "1 1+picture 1", "the picture on the page", 10_000);
      const before = await fileBytes(abs);

      // The cell ended with the picture, so it has a blank paragraph for the caret below it now. From there back into the first cell.
      const below = cell + 1;
      const own = wordView().layout.value?.tables?.[0]?.cells.find((c) => c.first <= cell && c.last >= cell);
      s.must(own?.last === below && wordView().probe.caret()?.paragraph === below, `the caret is below the picture in its cell (${wordView().probe.caret()?.paragraph}, expected ${below}; the cell has ${own?.first} to ${own?.last})`);
      await clickText(paraIndex("R1C1"), 1, true);
      const chosen = wordView().probe.selection();
      s.must(!!chosen && chosen.from.paragraph !== chosen.to.paragraph && [chosen.from.paragraph, chosen.to.paragraph].includes(below), "both cells are selected");
      await s.shot("before");
      await pickControl("table", "merge");
      await waitFor(async () => !sameBytes(await fileBytes(abs), before), "the merge in the file", 10_000);
      await settled();
      const merged = await inFile();
      s.check(merged === "R1C1+picture R1C3", `the first row in the file: ${merged}`);
      const xml = await documentXml(abs);
      s.check(count(xml, /<w:drawing\b/) === 1 && count(xml, /<w:gridSpan w:val="2"\/>/) === 1, "one picture, and one cell over two columns");
      s.check((await zipNames(abs)).some((n) => /^word\/media\/.+\.png$/.test(n)), "the picture's own part is in the file");
      await waitFor(() => onPage() === "2+picture 1", "the merged cell on the page", 10_000).catch(() => null);
      s.check(onPage() === "2+picture 1", `the first row on the page: ${onPage()}`);
      await verify(s, "merged", abs);
      await s.shot("merged");

      await wordKey("z", { meta: true });
      await waitFor(async () => (await inFile()) === "R1C1 ∅+picture R1C3", "both cells back in the file", 10_000).catch(() => null);
      await settled();
      const back = await inFile();
      s.check(back === "R1C1 ∅+picture R1C3", `the first row in the file after ⌘Z: ${back}`);
      s.check(sameBytes(await fileBytes(abs), before), "the file is byte for byte as before the merge");
      await waitFor(() => onPage() === "1 1+picture 1", "both cells back on the page", 10_000).catch(() => null);
      s.check(onPage() === "1 1+picture 1", `the first row on the page after ⌘Z: ${onPage()}`);
      await verify(s, "undone", abs);
      await s.shot("undone");
    });
  },
});
