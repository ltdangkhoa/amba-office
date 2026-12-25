/**
 * Word editing around footnote and endnote references and at the end of a
 * two-column section. The synthetic `word-notes-docx`
 * holds a two-column section whose paragraphs have a footnote and an endnote reference and
 * which ends on a paragraph holding the `w:sectPr`, then one column again. The
 * keyboard types right before and after each reference and takes it back with Backspace,
 * presses Backspace and Delete onto the reference (the reference and its footnote are deleted,
 * as in Word, and ⌘Z brings them back), presses Enter right after and right before a reference and joins again, and
 * types, presses Enter and joins in the section's last paragraph. After every step the file
 * passes the Office verifier; run with `--verify-layout` so every incremental layout is
 * checked against a full one.
 */
import { byTestId, sleep, waitFor } from "../dom";
import { officeVerify, openFromTree, projectWith, zipPart } from "../files";
import type { Harness, StepContext } from "../harness";
import { clickText, forgetRefusals, paragraphs, paraText, refusals, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const FILE = "desk/Chu thich va cot.docx";
const FOOT = "Văn bản có chú thích1 rồi viết tiếp.";
const END = "Kết luận có chú thích cuối bàii và hết câu.";
const SECT = "Cuối phần hai cột.";

const cps = (s: string) => Array.from(s);
const NFC = (s: string) => s.normalize("NFC");

/** The layout paragraph whose text starts with `start`. */
function find(start: string): number | null {
  if (!wordView().layout.value) return null;
  for (const [i, text] of paragraphs()) if (NFC(text).startsWith(NFC(start))) return i;
  return null;
}

/** Scrolls the page holding the place into view, then clicks there. */
async function clickAt(paragraph: number, offset: number): Promise<void> {
  const v = wordView();
  const f = (v.layout.value?.fragments ?? []).find((x) => x.paragraph === paragraph && offset >= x.start && offset <= x.end);
  const body = byTestId("word-pages-body", v.el);
  const tops = (v as unknown as { tops?: { value: number[] } }).tops?.value;
  if (f && body && tops) {
    const top = Math.max(0, (tops[f.page] ?? 0) + f.rect.y * v.scale.value - 80);
    if (Math.abs(body.scrollTop - top) > 40) {
      body.scrollTop = top;
      body.dispatchEvent(new Event("scroll"));
      await sleep(350);
    }
  }
  await clickText(paragraph, offset);
}

/** Runs `act` and waits until `want` holds for the layout, or a notice is shown: "done",
 * the notice's key, or "nothing". */
async function attempt(want: () => boolean, act: () => Promise<void>): Promise<string> {
  forgetRefusals();
  await act();
  await wordIdle(15_000);
  return waitFor(() => (want() ? "done" : refusals().find((e) => e.key)?.key ?? null), "the edit in the layout", 5000).catch(() => "nothing");
}

const at = (text: string, i: number) => NFC(paraText(i)) === NFC(text);

async function verified(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

/** Types "x" at `offset` of the paragraph reading `text`, checks the layout, then Backspace. */
async function typeAround(s: StepContext, text: string, offset: number, where: string) {
  const i = find(text.slice(0, 8))!;
  const t = cps(text);
  const typed = [...t.slice(0, offset), "x", ...t.slice(offset)].join("");
  const r = await attempt(() => at(typed, i), async () => {
    await clickAt(i, offset);
    await typeText("x");
  });
  s.check(r === "done", `"x" typed ${where} reads "${typed}" (${r})`);
  if (r !== "done") return;
  const b = await attempt(() => at(text, i), () => wordKey("Backspace"));
  s.check(b === "done", `Backspace takes it back (${b})`);
}

/** Enter at `offset` of the paragraph reading `text`, then Backspace joins the two again. */
async function enterAndJoin(s: StepContext, text: string, offset: number, where: string) {
  const i = find(text.slice(0, 8))!;
  const t = cps(text);
  const first = t.slice(0, offset).join("");
  const second = t.slice(offset).join("");
  const e = await attempt(() => at(first, i) && at(second, i + 1), async () => {
    await clickAt(i, offset);
    await wordKey("Enter");
  });
  s.check(e === "done", `Enter ${where} gives "${first}" | "${second}" (${e})`);
  if (e !== "done") return;
  const j = await attempt(() => at(text, i), () => wordKey("Backspace"));
  s.check(j === "done", `Backspace joins them again (${j})`);
}

const scenario: Scenario = {
  ref: "w3-notes-sections",
  title: "Word: typing around notes, Enter at a section's end",
  async run(h: Harness) {
    h.stepDeadlineMs = 180_000;
    let abs = "";
    const opened = await h.step("wn-0", "Open the notes and columns file", "The file opens in the Word page view; the reference labels read as part of their paragraphs.", async (s) => {
      const p = await projectWith(h, "Word Notes QA", [["word-notes-docx", FILE]]);
      abs = p.abs(FILE);
      await openFromTree(FILE);
      await wordReady();
      s.must(find(FOOT) !== null, `the footnote paragraph reads "${FOOT}"`);
      s.check(find(END) !== null, `the endnote paragraph reads "${END}"`);
      s.check(find(SECT) !== null, `the section's last paragraph reads "${SECT}"`);
      await verified(s, abs);
      await s.shot();
    });
    if (!opened) return;
    const label = cps("Văn bản có chú thích").length;
    await h.step("wn-1", "Type around a footnote reference", "Typing right before and right after the reference works and Backspace takes it back.", async (s) => {
      await typeAround(s, FOOT, label + 1, "after the footnote mark");
      await typeAround(s, FOOT, label, "before the footnote mark");
      const end = cps("Kết luận có chú thích cuối bài").length;
      await typeAround(s, END, end + 1, "after the endnote mark");
      await verified(s, abs);
      await s.shot();
    });
    await h.step("wn-2", "Backspace and Delete onto a reference", "Backspace after the reference mark deletes the reference and its footnote, as Word does; ⌘Z brings both back. Delete before the mark does the same.", async (s) => {
      const i = find(FOOT)!;
      const without = cps(FOOT).filter((_, k) => k !== label).join("");
      const footnotes = async () => (await zipPart(abs, "word/footnotes.xml")) ?? "";
      const notes = await footnotes();
      for (const [key, offset] of [["Backspace", label + 1], ["Delete", label]] as const) {
        const r = await attempt(() => at(without, i), async () => {
          await clickAt(i, offset);
          await wordKey(key);
        });
        s.check(r === "done", `${key} onto the mark deletes the reference (${r})`);
        const gone = await waitFor(async () => ((await footnotes()) !== notes && !/<w:footnote w:id="1">/.test(await footnotes()) ? true : null), "the footnote deleted", 12_000).catch(() => false);
        s.check(gone === true, `${key}: footnotes.xml no longer holds the note`);
        await verified(s, abs);
        const u = await attempt(() => at(FOOT, i), () => wordKey("z", { meta: true }));
        s.check(u === "done", `⌘Z brings the reference back (${u})`);
        const back = await waitFor(async () => ((await footnotes()) === notes ? true : null), "the footnote back", 12_000).catch(() => false);
        s.check(back === true, "⌘Z writes footnotes.xml back as it was");
      }
      s.check(at(FOOT, i), "the paragraph reads as before");
      await verified(s, abs);
    });
    await h.step("wn-3", "Enter around a reference", "Enter right after and right before the reference splits the paragraph with the mark intact; Backspace joins again.", async (s) => {
      await enterAndJoin(s, FOOT, label + 1, "after the footnote mark");
      await enterAndJoin(s, FOOT, label, "before the footnote mark");
      await verified(s, abs);
      await s.shot();
    });
    await h.step("wn-4", "Edit the last paragraph of the two-column section", "Typing, Enter and Backspace join in the paragraph that holds the section break; the break stays on the section's last paragraph.", async (s) => {
      await typeAround(s, SECT, 5, "in the section's last paragraph");
      await enterAndJoin(s, SECT, 9, "in the section's last paragraph");
      await enterAndJoin(s, SECT, cps(SECT).length, "at the end of the section's last paragraph");
      await verified(s, abs);
      await s.shot();
    });
  },
};

export default scenario;
