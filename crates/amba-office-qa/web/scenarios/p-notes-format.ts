/**
 * Speaker notes with formats (`deck-notes-pptx`, slide 1): a bold word, a line break and a date
 * field, which the notes pane shows as plain text. Typing in the pane changes only what was typed:
 * after every save the notes page is read from the disk. ⌘Z takes the file back to its bytes.
 */
import { press, waitFor } from "../dom";
import { count, fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipNames, zipPart } from "../files";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";
import { stripShows, viewer, viewTestId, written } from "../slides";

const FILE = "desk/Deck ghi chu.pptx";
const SLIDES = 2;
/** The notes as the pane shows them. */
const NOTES = "Nói chậm ở đây\nDòng một\ndòng hai\nNgày 20/11/2026";
const STEPS: Array<[id: string, short: string]> = [
  ["pf-1", "A letter typed into the notes keeps their formats"],
  ["pf-2", "A line added above and a word added below"],
  ["pf-3", "⌘Z restores the original bytes"],
];

const scenario: Scenario = {
  ref: "p-notes-format",
  title: "Typing in speaker notes keeps their formats",
  async run(h: Harness) {
    const p = await projectWith(h, "Slide notes format QA", [["deck-notes-pptx", FILE]]);
    const abs = p.abs(FILE);
    let original: Uint8Array = new Uint8Array();
    let current: Uint8Array = new Uint8Array();

    /** The paragraphs of the notes in the file, as XML. */
    async function paragraphs(): Promise<string[]> {
      const part = (await zipNames(abs)).find((n) => /^ppt\/notesSlides\/notesSlide\d+\.xml$/.test(n));
      const xml = (part && (await zipPart(abs, part))) || "";
      const body = /<p:sp>(?:(?!<\/p:sp>)[\s\S])*type="body"[\s\S]*?<\/p:sp>/.exec(xml)?.[0] ?? "";
      return body.match(/<a:p>[\s\S]*?<\/a:p>|<a:p\/>/g) ?? [];
    }
    const textOf = (xml: string) => (xml.match(/<a:t>([^<]*)<\/a:t>/g) ?? []).map((t) => t.replace(/<\/?a:t>/g, "")).join("").normalize("NFC");
    const bold = (xml: string) => (xml.match(/<a:r>[\s\S]*?<\/a:r>/g) ?? []).filter((r) => /\bb="1"/.test(r)).map(textOf).join();

    async function type(text: string, what: string) {
      const box = (await viewTestId("slides-notes-input")) as HTMLTextAreaElement;
      box.focus();
      box.value = text;
      box.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: text.slice(-1) }));
      current = await written(abs, current, SLIDES, what);
    }

    async function verify(s: StepContext) {
      const v = await officeVerify(abs);
      s.check(!v.problems.length, `the Office verifier passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    }

    const skipFrom = (n: number, failed: string) => STEPS.slice(n).forEach(([id, short]) => h.skip(id, short, "", `skipped: step ${failed} failed`));

    let ok = await h.step(...STEPS[0], "The notes of slide 1 have a bold word, a line break and a date. A full stop is typed after the first line: the file has it, and the bold word, the line break and the date are as they were.", async (s) => {
      await openFromTree(FILE);
      await viewTestId("slides-thumbs", 20_000);
      await stripShows(SLIDES, 20_000);
      original = current = await fileBytes(abs);
      const box = (await viewTestId("slides-notes-input")) as HTMLTextAreaElement;
      s.must(box.value.normalize("NFC") === NOTES, `the pane shows the notes: ${JSON.stringify(box.value)}`);
      const before = await paragraphs();
      s.must(before.length === 3 && bold(before[0]) === "chậm", `three paragraphs, "chậm" is bold (${before.length}, "${bold(before[0] ?? "")}")`);
      await type(NOTES.replace("ở đây", "ở đây."), "the full stop");
      const now = await paragraphs();
      s.check(now.length === 3, `still three paragraphs (${now.length})`);
      s.check(textOf(now[0]) === "Nói chậm ở đây." && bold(now[0]) === "chậm", `the first one: "${textOf(now[0])}", bold "${bold(now[0])}"`);
      s.check(now[1] === before[1] && count(now[1], /<a:br\b/) === 1, "the paragraph with the line break is as it was");
      s.check(now[2] === before[2] && now[2].includes('type="datetime1"'), "the paragraph with the date is as it was");
      await verify(s);
      await s.shot("notes-format");
    });
    if (!ok) return skipFrom(1, "pf-1");

    ok = await h.step(...STEPS[1], "A line is typed above the notes and a word after the date, in one save: every other paragraph keeps its own format, and the date is still a field.", async (s) => {
      const before = await paragraphs();
      await type(`Mở đầu\n${NOTES.replace("ở đây", "ở đây.")} nhé`, "the two changes");
      const now = await paragraphs();
      s.check(now.length === 4 && textOf(now[0]) === "Mở đầu", `four paragraphs, the new one first (${now.length}, "${textOf(now[0] ?? "")}")`);
      s.check(bold(now[1] ?? "") === "chậm", `"chậm" is still the bold word ("${bold(now[1] ?? "")}")`);
      s.check(now[2] === before[1], "the paragraph with the line break is as it was");
      s.check(textOf(now[3] ?? "") === "Ngày 20/11/2026 nhé" && (now[3] ?? "").includes('type="datetime1"'), `the date is still a field: "${textOf(now[3] ?? "")}"`);
      await verify(s);
    });
    if (!ok) return skipFrom(2, "pf-2");

    await h.step(...STEPS[2], "⌘Z once per save: the file is byte for byte the one that was opened, and the pane shows its notes.", async (s) => {
      const root = viewer()!;
      for (let n = 1; n <= 2; n++) {
        (document.activeElement as HTMLElement | null)?.blur();
        root.focus({ preventScroll: true });
        press("z", { meta: true }, root);
        current = await written(abs, current, SLIDES, `⌘Z ${n}`);
      }
      s.check(sameBytes(current, original), `after two ⌘Z the file is the original (${current.length} and ${original.length} bytes)`);
      const box = (await viewTestId("slides-notes-input")) as HTMLTextAreaElement;
      await waitFor(() => box.value.normalize("NFC") === NOTES, "the original notes in the pane", 5000);
      await verify(s);
    });
  },
};

export default scenario;
