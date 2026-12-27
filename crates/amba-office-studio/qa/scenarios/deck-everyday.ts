import { byTestId, click, press, testId, waitFor } from "amba-office-qa/dom";
import { fileBytes, openFromTree, projectWith, sameBytes } from "amba-office-qa/files";
import { fileSlides, isOn, stripShows, viewTestId } from "amba-office-qa/slides";
import type { Scenario } from "amba-office-qa/scenario";
import { files } from "../../src/host/files";
import { leave, notesText, openText, selectIn, slideRuns, slideShows, slideText, typeIn, typing, undo } from "../deck";
import { answer, tabOf, wordings } from "../host";
import { line, list, sound, unchanged } from "../steps";

const FILE = "desk/talk.pptx";
const COPY = "desk/talk copy.pptx";
const SLIDES = 6;
const TITLE = "Slide QA số 1";
const BODY = "Nội dung slide 1";
const TYPED = "Kế hoạch năm mới";
const NOTES = "Nói chậm ở đây.";

const state = () => byTestId("studio-state")?.textContent?.trim() ?? "";

const scenario: Scenario = {
  ref: "deck-everyday",
  title: "A person works on a slide deck",
  async run(h) {
    const p = await projectWith(h, "deck", [["deck-pptx", FILE]]);
    const abs = p.abs(FILE);
    const original = await fileBytes(abs);
    /** The bytes after a write; `before` is what the file had. */
    const changed = (before: Uint8Array, what: string) =>
      waitFor(async () => {
        const now = await fileBytes(abs);
        return sameBytes(now, before) ? null : now;
      }, `${what} in the file`, 15_000);
    /** One bytes for each change so far, the original first. */
    const versions = [original];

    const ok = await h.step("deck-1", "Open", "Click Open and choose a .pptx: its slides show, and the file stays as it was.", async (s) => {
      await openFromTree(FILE);
      await stripShows(SLIDES);
      s.check(slideShows(TITLE), "the first slide shows its title");
      s.check(wordings("saved").some((w) => state().startsWith(w)), `the window says: ${state()}`);
      s.check(line() === "", `no notice${line()}`);
      await unchanged(s, abs, original, "the file");
      await s.shot();
    });
    if (!ok) return;

    await h.step("deck-2", "Type", "Double-click the title and type another: it is on the slide and, without a save command, in the file. The rest of the slide is as it was.", async (s) => {
      typeIn(await openText(TITLE), TYPED);
      versions.push(await changed(original, "the title"));
      const text = await slideText(abs);
      s.check(text.includes(TYPED) && !text.includes(TITLE) && text.includes(BODY), `slide 1 in the file: ${text}`);
      await waitFor(() => slideShows(TYPED), "the title on the slide");
      await sound(s, abs);
    });

    await h.step("deck-3", "Format", "Select the first two words of the title and press ⌘I: only they are italic in the file.", async (s) => {
      const box = typing() ?? (await openText(TYPED));
      // The format commands are grey until a text is open.
      await waitFor(() => isOn("fb-bold") && isOn("fb-italic"), "the format commands to be enabled");
      // The titles of this deck are bold already.
      await selectIn(box, 0, "Kế hoạch".length);
      press("i", { meta: true }, box);
      versions.push(await changed(versions.at(-1)!, "the format"));
      const runs = await slideRuns(abs);
      const italic = runs.filter((r) => r.italic).map((r) => r.text).join("").trim();
      s.check(italic === "Kế hoạch", `italic in the file: "${italic}"`);
      s.check(runs.map((r) => r.text).join("").includes(TYPED), "the text is the same");
      await sound(s, abs);
      await s.shot();
      await leave();
    });

    await h.step("deck-4", "Notes", "Type into the notes under the slide: the file has them.", async (s) => {
      typeIn((await viewTestId("slides-notes-input")) as HTMLTextAreaElement, NOTES);
      versions.push(await changed(versions.at(-1)!, "the notes"));
      const notes = await notesText(abs);
      s.check(notes.includes(NOTES), `the notes in the file: ${notes}`);
      s.check((await fileSlides(abs)).length === SLIDES, "the deck has all its slides");
      await sound(s, abs);
    });

    await h.step("deck-5", "Undo and redo", "Press ⌘Z once for each change: the file goes back through the same bytes to its first ones. ⇧⌘Z as often brings every change back.", async (s) => {
      const last = versions.at(-1)!;
      let now = last;
      for (const [i, want] of [...versions.slice(0, -1).entries()].reverse()) {
        await undo();
        now = await changed(now, `undo ${versions.length - 1 - i}`);
        s.check(sameBytes(now, want), `after undo the file is as it was after ${i} changes`);
      }
      await unchanged(s, abs, original, "the file");
      for (let i = 1; i < versions.length; i++) {
        await undo(true);
        now = await changed(now, `redo ${i}`);
      }
      const text = await slideText(abs);
      s.check(text.includes(TYPED) && (await notesText(abs)).includes(NOTES), `slide 1 in the file: ${text}`);
      s.check((await slideRuns(abs)).some((r) => r.italic), "the italic words are italic again");
      await sound(s, abs);
    });

    await h.step("deck-6", "Save a copy", "Type and click Save a copy at once: the copy has the last keys too, and opens beside the file.", async (s) => {
      typeIn(await openText(TYPED), `${TYPED} A`);
      await answer("studio-save-copy", [COPY]);
      await waitFor(() => tabOf(COPY)?.classList.contains("active"), "the copy in front");
      s.check(wordings("copy_saved").some((w) => line() === w.replace("{name}", "talk copy.pptx")), `the line says: ${line()}`);
      s.check((await slideText(p.abs(COPY))).includes(`${TYPED} A`), "the copy has the last keys");
      s.check(sameBytes(await fileBytes(p.abs(COPY)), await fileBytes(abs)), "the copy is byte-identical");
      await sound(s, p.abs(COPY));
      await stripShows(SLIDES);
      click(await testId("studio-file-close", tabOf(COPY)!));
      await waitFor(() => !tabOf(COPY), "the copy to close");
    });

    await h.step("deck-7", "Close with keys that are not saved yet", "Type and close the file at once: it closes, and the file has the last keys.", async (s) => {
      const before = await fileBytes(abs);
      if (typing()) await leave();
      typeIn(await openText(TYPED), `${TYPED} BC`);
      await unchanged(s, abs, before, "right after the last key, the file");
      click(await testId("studio-file-close", tabOf(FILE)!));
      await waitFor(() => files.length === 0, "the file to close", 30_000);
      const text = await slideText(abs);
      s.check(text.includes(`${TYPED} BC`), `slide 1 in the file: ${text}`);
      s.check(line() === "", `no notice${line()}`);
      await sound(s, abs);
    });

    await h.step("deck-8", "Open again", "Open the file again: the slide and its notes show what the file has, and opening writes nothing.", async (s) => {
      const before = await fileBytes(abs);
      await openFromTree(FILE);
      await stripShows(SLIDES);
      s.check(slideShows(`${TYPED} BC`), "the slide shows the title");
      const notes = (await viewTestId("slides-notes-input")) as HTMLTextAreaElement;
      s.check(notes.value === NOTES, `the notes read: ${notes.value}`);
      await unchanged(s, abs, before, "the file");
      s.note(`names in the folder: ${(await list(p.abs("desk"))).join(", ")}`);
      await s.shot();
    });
  },
};
export default scenario;
