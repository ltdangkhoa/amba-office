/**
 * Speaker notes typed while somebody else changes the file (`deck-pptx`, slides 1 and 2). The
 * second writer goes past the editor, right as the notes are typed, so that their own save meets a
 * file that is no longer the one they were typed on. The notes stay and a bar says why, also on
 * another slide and with the pane hidden; only a click writes them; notes changed by the other
 * side are shown first; a closed file offers the text.
 *
 * After every step the file is read from the disk: nothing is written that was not asked for.
 */
import type { PptxSlideLayout } from "amba-office-vue/slides";
import { click, frames, sleep, waitFor } from "../dom";
import { closeFile, fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import type { Harness, StepContext } from "../harness";
import { hostCan, type QaDocument } from "../host";
import type { Scenario } from "../scenario";
import { inView, pickThumb, stripShows, viewer, viewTestId } from "../slides";

const FILE = "desk/Deck giu ghi chu.pptx";
/** Longer than the pause after which notes are saved. */
const PAUSE_MS = 1500;
const STEPS: Array<[id: string, short: string]> = [
  ["pn-1", "Somebody else changes another slide's notes"],
  ["pn-2", "Somebody else changes the same notes"],
  ["pn-3", "Another slide is shown before the notes are saved"],
  ["pn-4", "Discard keeps the other notes"],
  ["pn-5", "Close with notes that are not saved"],
];

/** A writer other than the editor on screen. Slides are 1-based and `base` is the version it
 * changes; it rejects when nothing was written. */
export interface OtherNotesWriter {
  setNotes(f: QaDocument, slide: number, text: string, base: string): Promise<unknown>;
  /** What the app shows about text a closed file did not get; null when it shows nothing. */
  keptNotice(): HTMLElement | null;
}

export const slideKeepNotes = (other: OtherNotesWriter): Scenario => ({
  ref: "p-keep-notes",
  title: "Speaker notes stay when somebody else changed the file",
  async run(h: Harness) {
    const p = await projectWith(h, "Slide keep notes QA", [["deck-pptx", FILE]]);
    const abs = p.abs(FILE);
    const file: QaDocument = { projectId: p.project.id, path: FILE };
    const layout = () => hostCan("slideLayout")(file) as Promise<PptxSlideLayout>;
    /** The notes of the 1-based slide in the file. */
    const inFile = async (slide: number) => (await layout()).slides[slide - 1].notes.normalize("NFC");
    const box = () => inView("slides-notes-input") as HTMLTextAreaElement | null;
    const bar = () => inView("slides-notes-held");
    const barText = () => bar()?.textContent?.normalize("NFC") ?? "";
    const barState = (state: string) => waitFor(() => bar()?.dataset.state === state, `the bar saying "${state}"`, 10_000);

    /** Types `mine` into the notes of the slide shown, while somebody else writes `theirs` to `slide`. */
    async function typeDuring(mine: string, slide: number, theirs: string) {
      const el = (await viewTestId("slides-notes-input")) as HTMLTextAreaElement;
      const l = await layout();
      const done = other.setNotes(file, slide, theirs, l.fileVersion);
      el.focus();
      el.value = mine;
      el.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: mine.slice(-1) }));
      await done;
    }

    /** A pause and leaving the pane write nothing, and the pane keeps its text. */
    async function stays(s: StepContext, mine: string) {
      const before = await fileBytes(abs);
      box()?.blur();
      await sleep(PAUSE_MS);
      s.check(box()?.value === mine, `the pane still holds "${mine}" ("${box()?.value}")`);
      s.check(sameBytes(await fileBytes(abs), before), "nothing is written by itself");
    }

    async function save() {
      const b = await waitFor(() => {
        const el = inView("slides-notes-held-save") as HTMLButtonElement | null;
        return el && !el.disabled ? el : null;
      }, "the save button", 10_000);
      click(b);
      await waitFor(() => !bar(), "the bar to go", 15_000);
      await frames(2);
    }

    async function verify(s: StepContext) {
      const v = await officeVerify(abs);
      s.check(!v.problems.length, `the Office verifier passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    }

    const skipFrom = (n: number, failed: string) => STEPS.slice(n).forEach(([id, short]) => h.skip(id, short, "", `skipped: step ${failed} failed`));

    let ok = await h.step(...STEPS[0], "Notes are typed for slide 1 while somebody else writes notes for slide 2: the pane keeps the text and a bar says it is not saved. A pause and leaving the pane write nothing. \"Save\" writes them, and the other notes are still there.", async (s) => {
      await openFromTree(FILE);
      await viewTestId("slides-thumbs", 20_000);
      await stripShows(6, 20_000);
      await typeDuring("Ghi chú của tôi", 2, "Ghi chú slide 2 của người khác");
      await barState("same");
      await stays(s, "Ghi chú của tôi");
      s.check((await inFile(1)) !== "Ghi chú của tôi", "the file does not have them yet");
      await s.shot("keep-notes-bar");
      await save();
      const [one, two] = [await inFile(1), await inFile(2)];
      s.check(one === "Ghi chú của tôi" && two === "Ghi chú slide 2 của người khác", `the notes in the file: "${one}", "${two}"`);
      await verify(s);
    });
    if (!ok) return skipFrom(1, "pn-1");

    ok = await h.step(...STEPS[1], "The notes of slide 1 are typed while somebody else changes the same notes: the bar shows theirs before anything is written over them. Only the button replaces them.", async (s) => {
      await typeDuring("Bản của tôi", 1, "Bản của người khác");
      await barState("changed");
      s.check(barText().includes("Bản của người khác"), `the bar shows their notes: ${barText()}`);
      await stays(s, "Bản của tôi");
      s.check((await inFile(1)) === "Bản của người khác", "the file still has their notes");
      await s.shot("keep-notes-changed");
      await save();
      const now = await inFile(1);
      s.check(now === "Bản của tôi", `the notes in the file after replacing: "${now}"`);
      await verify(s);
    });
    if (!ok) return skipFrom(2, "pn-2");

    ok = await h.step(...STEPS[2], "The same again, but slide 3 is shown at once: the bar names slide 1, slide 3 shows its own notes, also with the pane hidden the bar stays, and back on slide 1 the typed notes are there.", async (s) => {
      await typeDuring("Gõ rồi đi", 1, "Người khác sửa tiếp");
      await pickThumb(2);
      await barState("changed");
      s.check(/\b1\b/.test(barText()), `the bar names slide 1: ${barText()}`);
      const own = await inFile(3);
      s.check(box()?.value.normalize("NFC") === own, `slide 3 shows its own notes ("${box()?.value}", in the file "${own}")`);
      click(await viewTestId("slides-notes-toggle"));
      await frames(2);
      s.check(!box() && !!bar(), "with the pane hidden the bar is still there");
      click(await viewTestId("slides-notes-toggle"));
      await pickThumb(0);
      await waitFor(() => box()?.value === "Gõ rồi đi", "the typed notes back on slide 1", 5000);
      s.check((await inFile(1)) === "Người khác sửa tiếp", "the file still has their notes");
      await s.shot("keep-notes-back");
    });
    if (!ok) return skipFrom(3, "pn-3");

    ok = await h.step(...STEPS[3], "The typed notes are discarded: the file is not written and the pane shows the other notes.", async (s) => {
      const before = await fileBytes(abs);
      click(await viewTestId("slides-notes-held-discard"));
      await waitFor(() => !bar(), "the bar to go", 5000);
      await sleep(PAUSE_MS);
      s.check(sameBytes(await fileBytes(abs), before), "the file is as the other writer left it");
      s.check(box()?.value === "Người khác sửa tiếp", `the pane shows the other notes ("${box()?.value}")`);
    });
    if (!ok) return skipFrom(4, "pn-4");

    await h.step(...STEPS[4], "The file is closed while notes are not saved: they are not written, and a notice of the app offers them.", async (s) => {
      s.check(!other.keptNotice(), "no such notice before");
      await typeDuring("Ghi chú lúc đóng", 1, "Bản sau cùng");
      await barState("changed");
      await closeFile(FILE);
      const notice = await waitFor(other.keptNotice, "the notice with the text", 10_000);
      s.check((notice.textContent ?? "").normalize("NFC").includes("Ghi chú lúc đóng"), `the notice: ${notice.textContent}`);
      s.check(!viewer(), "the slide view is closed");
      const now = await inFile(1);
      s.check(now === "Bản sau cùng", `the notes in the file: "${now}"`);
      await s.shot("keep-notes-closed");
    });
  },
});
