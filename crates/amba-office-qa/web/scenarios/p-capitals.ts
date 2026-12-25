/**
 * Editing text that a slide draws in capitals (`a:rPr cap="all"` or `"small"`), in the synthetic
 * `deck-capitals-pptx`. The file has small letters and a bold "2026" in each of three texts, one of
 * them with "ß", whose capital has two letters. What is edited is the file's text: one typed letter
 * changes neither the other letters nor the runs, undo gives the slide back byte for byte, find
 * marks the text as it is written, and a replacement keeps its own letters.
 *
 * The slide view has a find bar and no replace; the app hands in the write that replaces.
 */
import { press, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import type { Harness, StepContext } from "../harness";
import { hostCan } from "../host";
import { inView, viewer, written } from "../slides";
import type { Scenario } from "../scenario";

const FILE = "desk/Capitals.pptx";
const PART = "ppt/slides/slide1.xml";
/** The texts by shape id. */
const TEXTS = [
  { step: "pcap-2", id: "2", what: "the title", cap: "all", runs: ["Báo cáo ", "2026", " quý III"] },
  { step: "pcap-3", id: "3", what: "the text in small capitals", cap: "small", runs: ["Báo cáo ", "2026", " quý III"] },
  { step: "pcap-4", id: "4", what: 'the text with "ß"', cap: "all", runs: ["Straße ", "2026", " groß"] },
] as const;

interface Run {
  text: string;
  bold: boolean;
  cap: string | null;
}

/** The runs of shape `id` in a slide part. */
function runsIn(xml: string, id: string): Run[] {
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  const shape = Array.from(doc.getElementsByTagName("p:sp")).find((e) => e.getElementsByTagName("p:cNvPr")[0]?.getAttribute("id") === id);
  return Array.from(shape?.getElementsByTagName("a:r") ?? []).map((r) => {
    const look = r.getElementsByTagName("a:rPr")[0];
    return { text: r.getElementsByTagName("a:t")[0]?.textContent ?? "", bold: look?.getAttribute("b") === "1", cap: look?.getAttribute("cap") ?? null };
  });
}

const textOf = (runs: Run[]) => runs.map((r) => r.text).join("");
const boldOf = (runs: Run[]) => runs.filter((r) => r.bold).map((r) => r.text).join("|");

/** Where two texts part, with what each has there. */
function difference(was: string, now: string): string {
  let i = 0;
  while (i < Math.min(was.length, now.length) && was[i] === now[i]) i++;
  const at = (t: string) => JSON.stringify(t.slice(Math.max(0, i - 40), i + 80));
  return `${was.length} and ${now.length} characters, different from ${i} on: ${at(was)} is now ${at(now)}`;
}

/** `replaceText`: replaces `find` in the whole deck, letter by letter as given, past the view. */
export const slideCapitals = (replaceText: (at: { abs: string; projectId: string }, find: string, replace: string) => Promise<unknown>): Scenario => ({
  ref: "p-capitals",
  title: "Slide text drawn in capitals keeps its own letters",
  async run(h: Harness) {
    h.stepDeadlineMs = 60_000;
    let abs = "";
    let pid = "";
    const part = async () => (await zipPart(abs, PART)) ?? "";
    const input = () => viewer()?.querySelector<HTMLTextAreaElement>('[data-testid="slide-typing-input"]') ?? null;

    /** The letters, the bold run and the capitals of a text in the file, each on its own. */
    async function fileHas(s: StepContext, id: string, want: readonly [string, string, string], cap: string, after: string) {
      const runs = runsIn(await part(), id);
      s.check(textOf(runs) === want.join(""), `${after}: the letters in the file are "${textOf(runs)}"`);
      s.check(boldOf(runs) === want[1], `${after}: bold in the file is "${boldOf(runs)}"`);
      s.check(runs.length === 3 && runs.every((r, i) => r.text === want[i]), `${after}: the runs are ${JSON.stringify(runs.map((r) => r.text))}`);
      s.check(runs.every((r) => r.cap === cap), `${after}: every run has cap="${cap}" (${runs.map((r) => r.cap).join(", ")})`);
    }

    async function edit(id: string): Promise<HTMLTextAreaElement> {
      const layout = await hostCan("slideLayout")({ projectId: pid, path: FILE }, "vi");
      const line = layout.texts.find((t) => t.slide === 0 && (t.editShape ?? t.shape) === id);
      if (!line) throw new Error(`the layout has no text of shape ${id}`);
      const main = viewer()!.querySelector<HTMLElement>('[data-testid="slides-main"]')!;
      const box = main.getBoundingClientRect();
      const scale = box.width / layout.width;
      const at = { clientX: box.left + (line.rect.x + line.rect.w / 2) * scale, clientY: box.top + (line.rect.y + line.rect.h / 2) * scale };
      main.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true, composed: true, ...at }));
      return waitFor(() => input(), "the typing textarea", 5000);
    }

    async function verified(s: StepContext) {
      const v = await officeVerify(abs);
      s.check(!v.problems.length, `the file check passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    }

    const opened = await h.step("pcap-1", "Open the deck", 'Open Capitals.pptx: three texts are drawn in capitals. In the file they have small letters and "2026" in bold.', async (s) => {
      const p = await projectWith(h, "Capitals QA", [["deck-capitals-pptx", FILE]]);
      abs = p.abs(FILE);
      pid = p.project.id;
      await openFromTree(FILE);
      await testId("slide-deck-viewer", document, 20_000);
      for (const t of TEXTS) await fileHas(s, t.id, t.runs, t.cap, t.what);
      await s.shot();
    });
    if (!opened) return;

    for (const t of TEXTS) {
      const [before, bold, after] = t.runs;
      await h.step(t.step, `Type a letter into ${t.what}, then undo`, `Double-click ${t.what}: the text to edit is "${t.runs.join("")}". Type "x" at its end: the saved file has "x" more, the other letters are as they were and only "${bold}" is bold. Esc and ⌘Z: the slide has its original bytes.`, async (s) => {
        const file = await fileBytes(abs);
        const slide = await part();
        const ta = await edit(t.id);
        s.check(ta.value === t.runs.join(""), `editing "${ta.value}"`);
        ta.focus({ preventScroll: true });
        ta.setSelectionRange(ta.value.length, ta.value.length);
        ta.dispatchEvent(new Event("select", { bubbles: true }));
        await sleep(100);
        ta.setRangeText("x", ta.selectionStart, ta.selectionEnd, "end");
        ta.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: "x" }));
        const typed = await written(abs, file, 1, "the typed letter");
        await fileHas(s, t.id, [before, bold, `${after}x`], t.cap, "one letter typed");
        await verified(s);
        await s.shot();

        press("Escape", {}, input()!);
        await waitFor(() => !input(), "edit mode to end", 15_000);
        (document.activeElement as HTMLElement | null)?.blur();
        const root = viewer()!;
        root.focus({ preventScroll: true });
        press("z", { meta: true }, root);
        const undone = await written(abs, typed, 1, "the undo");
        const now = await part();
        s.check(now === slide, `undo gives back the original bytes of ${PART}${now === slide ? "" : `: ${difference(slide, now)}`}`);
        s.check(sameBytes(undone, file), `the whole file is as it was (${file.length} and ${undone.length} bytes)`);
      });
    }

    await h.step("pcap-5", "Find and replace", `⌘F finds "quý III" in the title and in the text in small capitals, "groß" in the text with "ß". Replacing "quý III" with "Quý tư" and "groß" with "Klein" writes exactly these letters; the rest of the run, the bold "2026" and the capitals stay. Find then has the new text.`, async (s) => {
      const root = viewer()!;
      root.focus({ preventScroll: true });
      press("f", { meta: true }, root);
      const field = await waitFor(() => inView("slides-find-input") as HTMLInputElement | null, "the find field", 5000);
      const count = () => inView("slides-find-count")?.textContent?.trim() ?? "";
      const finds = async (query: string, want: string) => {
        field.value = query;
        field.dispatchEvent(new Event("input", { bubbles: true }));
        await waitFor(() => count() === want, `"${query}" at ${want}`, 5000).catch(() => undefined);
        const marks = inView("slides-main")!.querySelectorAll('.slide-mark[data-mark="current"]').length;
        s.check(count() === want && marks === 1, `find "${query}": ${count() || "nothing"}, ${marks} marked`);
      };
      await finds("quý III", "1/2");
      await finds("groß", "1/1");
      let was = await fileBytes(abs);
      await replaceText({ abs, projectId: pid }, "quý III", "Quý tư");
      was = await written(abs, was, 1, "the first replacement");
      await replaceText({ abs, projectId: pid }, "groß", "Klein");
      await written(abs, was, 1, "the second replacement");
      const [title, small, sharp] = TEXTS;
      await fileHas(s, title.id, ["Báo cáo ", "2026", " Quý tư"], title.cap, title.what);
      await fileHas(s, small.id, ["Báo cáo ", "2026", " Quý tư"], small.cap, small.what);
      await fileHas(s, sharp.id, ["Straße ", "2026", " Klein"], sharp.cap, sharp.what);
      await verified(s);
      await finds("Quý tư", "1/2");
      await finds("Klein", "1/1");
      await s.shot();
    });
  },
});
