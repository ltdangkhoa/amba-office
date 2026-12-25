/**
 * The Word format bar as a person uses it on `format-select-docx`:
 * - a whole paragraph whose last line is nearly full is selected and made bold: it rewraps onto
 *   one more line and the selection still covers every character and both new lines; ⌘B again
 *   gives back the original `word/document.xml`; the same for italic and a colour (⌘Z back);
 * - the caret right after a bold (italic, red) word, " và thêm chữ" typed: every typed
 *   character takes the word's format in the file, and in no sampled frame is the word (or the
 *   typed text) drawn without it, neither before the layout has answered for the text nor after;
 * - bold pressed with no selection at a paragraph's end, then typing: the typed text is bold
 *   while typed and in the file;
 * - bold pressed, two words, bold pressed again, one more word, a key at a time as a person
 *   types: the two words are bold in the file and what follows is not;
 * - Enter behind bold text, one word: the new paragraph's text is bold on the page and in the file, for
 *   bold just switched on and typed and for bold text that was there, without a rest and at a person's pace;
 * - Enter right after bold was pressed, and behind a word typed after bold was switched off: the new paragraph goes
 *   by what was pressed;
 * - bold, a word and the file closed at once: opened again, the word is bold;
 * - in a file of 151 pages, how long Enter and the letters after it take to show behind plain text, behind text whose
 *   format is not written yet and right after bold was pressed (measured, without a limit);
 * - in the same file, with the new pages kept back: Enter behind a word just made bold shows the new paragraph
 *   and the word typed in it, bold, as behind a plain word, and the pages are laid out as often; then ⌘Z to
 *   the file as it was and ⌘⇧Z to the same file again.
 */
import type { DisplayList, GlyphRunItem } from "amba-office-render";
import { frames, sleep, waitFor } from "../dom";
import { closeFile, fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import { pickControl } from "../grid";
import type { Harness, StepContext } from "../harness";
import { withPagesHeld } from "../pagesHeld";
import { bodyParas, clickText, documentXml, layoutVersion, paragraphs, paraIndex, paraText, runs, typeText, wordIdle, wordKey, wordReady, wordView, type BodyPara } from "../word";
import { callsIn, fireChar, fireKey, LAYOUT_CALLS, shownWhen, stat, traceIpc, typedAnswered, viewPainted, type LayoutCalls } from "../wordFeel";
import { caretPt, reveal, settled } from "../wordHunt";
import type { Scenario } from "../scenario";

const FILE = "desk/Chon dinh dang.docx";
const TYPED = " và thêm chữ";
/** 151 pages, opened for the last two steps only. */
const LONG = "desk/Dinh dang dai.docx";
const LONG_STEP = "wfs-18";
const HELD_STEP = "wfs-19";

/** The body of `word/document.xml` (the declaration before it is written anew by any save). */
const bodyOf = (xml: string) => xml.slice(xml.indexOf("<w:body>"));

/** Paragraph `i`'s painted lines, top to bottom, as `page:line` (null while a page is not painted). */
function paraLines(i: number): string[] | null {
  const v = wordView();
  const frags = v.layout.value!.fragments.filter((f) => f.paragraph === i);
  const out: string[] = [];
  for (const page of [...new Set(frags.map((f) => f.page))]) {
    const lines = v.probe.lines(page);
    if (!lines) return null;
    lines.forEach((l, n) => l.paragraph === i && out.push(`${page}:${n}`));
  }
  return out;
}

/** How full paragraph `i`'s last line is (0–1 of its box), null when not painted. */
function lastFill(i: number): number | null {
  const v = wordView();
  const frags = v.layout.value!.fragments.filter((f) => f.paragraph === i);
  const f = frags[frags.length - 1];
  const lines = (f && v.probe.lines(f.page))?.filter((l) => l.paragraph === i) ?? [];
  const chars = lines[lines.length - 1]?.chars ?? [];
  return chars.length ? (chars[chars.length - 1].x1 - f.rect.x) / f.rect.w : null;
}

/** The selection as paragraph offsets and the painted lines its ends are on. */
function selection(): { from: string; to: string; lines: [string, string] } | null {
  const r = wordView().probe.selection();
  return r && { from: `${r.from.paragraph}:${r.from.offset}`, to: `${r.to.paragraph}:${r.to.offset}`, lines: [`${r.from.page}:${r.from.line}`, `${r.to.page}:${r.to.line}`] };
}

/** The text of `p` whose runs have `prop` on, and the rest. */
function split(p: BodyPara | undefined, prop: string): { on: string; off: string } {
  const rs = p ? runs(p.el, prop) : [];
  return { on: rs.filter((r) => r.on).map((r) => r.text).join(""), off: rs.filter((r) => !r.on).map((r) => r.text).join("") };
}

const para = async (abs: string, start: string) => bodyParas(await documentXml(abs)).find((p) => p.text.startsWith(start));

/** A write of the bar landed and its layout is painted. */
async function relaid(abs: string, before: Uint8Array, version: string, what: string) {
  await waitFor(async () => !sameBytes(await fileBytes(abs), before), `${what} written`, 10_000);
  await waitFor(() => layoutVersion() !== version, `${what} laid out`, 10_000);
  await wordIdle();
  await frames(4);
}

async function verified(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

interface Look {
  ch: string;
  bold: boolean;
  italic: boolean;
  fill: string;
}

/** The typed text as the page draws it before the layout: each character's look (null: no patch). */
function patchLooks(): Look[] | null {
  const svg = wordView().el.querySelector('svg[data-patch="true"]');
  if (!svg) return null;
  const out: Look[] = [];
  for (const t of Array.from(svg.querySelectorAll("tspan"))) {
    const cs = getComputedStyle(t);
    const bold = cs.fontWeight === "bold" || Number(cs.fontWeight) >= 600;
    for (const ch of Array.from((t.textContent ?? "").normalize("NFC"))) out.push({ ch, bold, italic: cs.fontStyle === "italic", fill: cs.fill });
  }
  return out;
}

/** Without blanks: the layout's own runs, which draw a line once it has answered, have none between the words. */
const bare = (t: string) => t.normalize("NFC").replace(/\s/g, "");

interface Sampled {
  /** Frames judged: before the layout had answered for the whole text, on the line it answered, and until the page came. */
  before: number;
  answered: number;
  later: number;
  wordBad: number;
  typedBad: number;
  /** What was drawn in the first frame that did not have the text. */
  unread: string | null;
}

/**
 * Types `text` one key at a time after `lead` + `word`, sampling the drawn patch after each key and on the
 * frames after the last one until the layout lands: frames where the word, or the text typed so far, is
 * drawn without the look `has`. The pages are kept back for the last key until the layout has answered for
 * the text, so its own line is judged too.
 */
export async function typeSampled(lead: string, word: string, text: string, has: (l: Look) => boolean, app: LayoutCalls = LAYOUT_CALLS): Promise<Sampled> {
  const r: Sampled = { before: 0, answered: 0, later: 0, wordBad: 0, typedBad: 0, unread: null };
  const from = Array.from(bare(lead)).length;
  const to = Array.from(bare(lead + word)).length;
  const sample = (typed: string, when: "before" | "answered" | "later" = "before") => {
    const looks = patchLooks()?.filter((l) => l.ch.trim());
    if (!looks) return;
    const line = looks.map((l) => l.ch).join("");
    const want = bare(lead + word + typed);
    const at = line.indexOf(want);
    if (at < 0) return void (r.unread ??= line);
    r[when]++;
    if (!looks.slice(at + from, at + to).every(has)) r.wordBad++;
    if (!looks.slice(at + to, at + Array.from(want).length).every(has)) r.typedBad++;
  };
  const chars = Array.from(text);
  for (let k = 0; k < chars.length - 1; k++) {
    await typeText(chars[k]);
    sample(chars.slice(0, k + 1).join(""));
  }
  await withPagesHeld(app.layoutCommands, async () => {
    const t0 = performance.now();
    await typeText(chars[chars.length - 1]);
    if (!(await typedAnswered(t0, () => sample(text), app.typedCommand))) return;
    for (let k = 0; k < 3; k++) {
      sample(text, "answered");
      await frames(1);
    }
  });
  for (let k = 0; k < 30 && patchLooks(); k++) {
    await frames(1);
    sample(text, "later");
  }
  return r;
}

const framesOf = (r: Sampled) => r.before + r.answered + r.later;

/** Red when a frame shows it drawn otherwise, and when there was nothing to judge. */
function judged(s: StepContext, r: Sampled, what: string) {
  s.note(`frames sampled with the patch drawn: ${r.before} before the layout's answer, ${r.answered} with it, ${r.later} until the page came`);
  s.check(r.before > 0, "the typed text was drawn ahead of the layout");
  s.check(r.answered > 0, "the line the layout answered for the typed text was judged");
  s.check(r.unread === null, `every frame has the text${r.unread === null ? "" : `: one had "${r.unread}"`}`);
  s.check(r.typedBad === 0, `the typed text drawn ${what} (${r.typedBad} of ${framesOf(r)} frames otherwise)`);
}

export const wordFormatSelect = (app: LayoutCalls): Scenario => ({
  ref: "w-format-select",
  title: "Word format: selection kept, typing takes the format before the caret",
  async run(h: Harness) {
    let abs = "";
    let original = "";
    let target = -1;
    traceIpc();
    const opened = await h.step("wfs-0", "Open the file", "format-select-docx opens laid out.", async (s) => {
      const p = await projectWith(h, "Word Format Select QA", [["format-select-docx", FILE], ["perf-docx", LONG, [LONG_STEP, HELD_STEP]]]);
      abs = p.abs(FILE);
      original = bodyOf(await documentXml(abs));
      await openFromTree(FILE);
      await wordReady();
      // The candidate whose last line is fullest: bold wraps it onto one more line.
      let best = -1;
      for (const [i, text] of paragraphs()) {
        if (!text.startsWith("Ứng viên")) continue;
        const f = lastFill(i);
        if (f !== null && (target < 0 || f > best)) [target, best] = [i, f];
      }
      s.must(target >= 0, "a painted candidate paragraph");
      s.note(`candidate ${target} ("${paraText(target).slice(0, 14)}…"), last line ${(best * 100).toFixed(0)}% full, ${paraLines(target)?.length} lines`);
      await s.shot();
    });
    if (!opened) return;

    const len = () => Array.from(paraText(target)).length;
    const whole = () => ({ from: `${target}:0`, to: `${target}:${len()}` });
    /** The selection covers paragraph `target` whole: its offsets and its first and last line. */
    const checkWhole = (s: StepContext, what: string) => {
      const sel = selection();
      const lines = paraLines(target) ?? [];
      s.check(!!sel && sel.from === whole().from && sel.to === whole().to, `${what}: the selection is the whole paragraph (${sel ? `${sel.from}–${sel.to}` : "none"}, want ${whole().from}–${whole().to})`);
      s.check(!!sel && sel.lines[0] === lines[0] && sel.lines[1] === lines[lines.length - 1], `${what}: it runs from the first to the last of its ${lines.length} lines (${sel?.lines.join("–")}; lines ${lines.join(",")})`);
    };
    /** Presses `key` with ⌘ on the selection and waits for the write and its layout. */
    const toggle = async (key: string, what: string) => {
      const before = await fileBytes(abs);
      const v = layoutVersion();
      await wordKey(key, { meta: true });
      await relaid(abs, before, v, what);
    };

    let linesBefore = 0;
    await h.step("wfs-1", "Bold keeps the whole rewrapped selection", "A whole paragraph made bold rewraps onto one more line; the selection still covers all of it.", async (s) => {
      await clickText(target, 0);
      await clickText(target, len(), true);
      s.must(!!selection(), "the paragraph is selected");
      linesBefore = paraLines(target)?.length ?? 0;
      await toggle("b", "bold");
      const ps = bodyParas(await documentXml(abs));
      const p = ps.find((x) => x.text === paraText(target));
      const pb = split(p, "b");
      s.check(!!p && pb.off === "" && pb.on === paraText(target), `the whole paragraph is bold in the file (not bold: "${pb.off.slice(0, 30)}")`);
      s.check(ps.filter((x) => x !== p && split(x, "b").on.startsWith("Ứng viên")).length === 0, "no other candidate is bold");
      const now = paraLines(target)?.length ?? 0;
      s.check(now === linesBefore + 1, `bold rewraps it onto one more line (${linesBefore} → ${now})`);
      checkWhole(s, "after bold");
      await verified(s, abs);
      await s.shot();
    });

    await h.step("wfs-2", "Unbold gives back the bytes", "⌘B again on the kept selection unbolds all of it: document.xml is the original again.", async (s) => {
      checkWhole(s, "before");
      await toggle("b", "not bold");
      s.check(bodyOf(await documentXml(abs)) === original, "word/document.xml's body is byte for byte the original");
      s.check((paraLines(target)?.length ?? 0) === linesBefore, `back on ${linesBefore} lines`);
      checkWhole(s, "after not bold");
      await s.shot();
    });

    await h.step("wfs-3", "Italic and a colour keep the selection", "⌘I twice and a red font colour (then ⌘Z) keep the whole selection; the file comes back to the original.", async (s) => {
      await toggle("i", "italic");
      checkWhole(s, "after italic");
      const p = bodyParas(await documentXml(abs)).find((x) => x.text === paraText(target));
      s.check(split(p, "i").off === "", "the whole paragraph is italic");
      await toggle("i", "not italic");
      checkWhole(s, "after not italic");
      s.check(bodyOf(await documentXml(abs)) === original, "⌘I twice: the original body");
      let before = await fileBytes(abs);
      let v = layoutVersion();
      await pickControl("fontColor", "FF0000", true);
      await relaid(abs, before, v, "the colour");
      checkWhole(s, "after the colour");
      const c = bodyParas(await documentXml(abs)).find((x) => x.text === paraText(target));
      s.check(split(c, "color").off === "", "the whole paragraph is red");
      before = await fileBytes(abs);
      v = layoutVersion();
      await wordKey("z", { meta: true });
      await relaid(abs, before, v, "⌘Z");
      checkWhole(s, "after ⌘Z");
      s.check(bodyOf(await documentXml(abs)) === original, "⌘Z: the original body");
      await s.shot();
    });

    const typedAfter = (id: string, word: string, prop: string, what: string, has: (l: Look) => boolean) =>
      h.step(id, `Typing after the ${what} word`, `The caret right after the ${what} word, "${TYPED}" typed: every typed character is ${what} in the file, and no frame draws the word or the typed text otherwise.`, async (s) => {
        const i = paraIndex(`Chữ ${word}`);
        await clickText(i, Array.from(`Chữ ${word}`).length);
        const r = await typeSampled("Chữ ", word, TYPED, has, app);
        judged(s, r, what);
        s.check(r.wordBad === 0, `the ${what} word never drawn otherwise (${r.wordBad} of ${framesOf(r)} frames)`);
        await wordIdle();
        const p = await para(abs, `Chữ ${word}`);
        const f = split(p, prop);
        s.check(f.on === word + TYPED, `"${word + TYPED}" is ${what} in the file (${what}: "${f.on}")`);
        s.check(f.off === "Chữ  tiếp theo đây.", `the rest is not ("${f.off}")`);
        await verified(s, abs);
        await s.shot();
      });
    await typedAfter("wfs-4", "đậm", "b", "bold", (l) => l.bold);
    await typedAfter("wfs-5", "nghiêng", "i", "italic", (l) => l.italic);
    await typedAfter("wfs-6", "màu", "color", "red", (l) => /^rgb\(255, 0, 0\)$/.test(l.fill));

    await h.step("wfs-7", "Bold at a caret, then typing", "⌘B with no selection at the paragraph's end, then \" mới\" typed: the typed text is bold while typed and in the file.", async (s) => {
      const i = paraIndex("Chữ nghiêng");
      const text = paraText(i);
      await clickText(i, Array.from(text).length);
      s.must(!selection(), "a caret, no selection");
      await wordKey("b", { meta: true });
      const r = await typeSampled("đây.", "", " mới", (l) => l.bold, app);
      judged(s, r, "bold");
      await wordIdle();
      const f = await fileShowsBold(abs, "Chữ nghiêng");
      s.check(f.on === " mới", `only " mới" is bold in the file (bold: "${f.on}")`);
      await verified(s, abs);
      await s.shot();
    });

    for (const [n, start, pause] of [[8, "Chữ màu", 130], [9, "Chữ đậm", 300]] as const) {
      await h.step(`wfs-${n}`, `Bold on and off again while typing, a key every ${pause} ms`, "⌘B at the paragraph's end, \" mot hai\", ⌘B, \" sau\" without a rest: in the file \" mot hai\" is bold and \" sau\" is not.", async (s) => {
        const i = paraIndex(start);
        const text = paraText(i);
        const was = split(await para(abs, start), "b");
        await clickText(i, Array.from(text).length);
        const type = async (words: string) => {
          for (const ch of Array.from(words)) {
            await typeText(ch);
            await sleep(pause);
          }
        };
        await wordKey("b", { meta: true });
        await type(" mot hai");
        await wordKey("b", { meta: true });
        await type(" sau");
        const now = () => para(abs, start).then((p) => ({ text: p?.text, ...split(p, "b") }));
        await waitFor(async () => (await now()).off === `${was.off} sau`, "the formats written", 8000).catch(() => {});
        await wordIdle();
        const f = await now();
        s.check(f.text === `${text} mot hai sau`, `all of it is in the file, in order ("${f.text}")`);
        s.check(f.on === `${was.on} mot hai`, `" mot hai" is bold in the file (bold: "${f.on}")`);
        s.check(f.off === `${was.off} sau`, `" sau" is not ("${f.off}")`);
        await verified(s, abs);
        await s.shot();
      });
    }

    // "Chữ màu" and "Chữ đậm" end plain by now, "Chữ nghiêng" with the bold word of wfs-7.
    for (const [n, start, pause] of [[10, "Chữ màu", 0], [11, "Chữ đậm", 130]] as const) {
      await h.step(`wfs-${n}`, `Bold, a word, Enter, a word (${pause ? `a key every ${pause} ms` : "without a rest"})`, `⌘B at the paragraph's end, " một", Enter, "hai": the new paragraph's "hai" is bold on the page and in the file, like the word before the Enter.`, async (s) => {
        const i = paraIndex(start);
        const text = paraText(i);
        await clickText(i, Array.from(text).length);
        await wordKey("b", { meta: true });
        await enterBehindBold(s, abs, { above: `${text} một`, typed: " một", word: "hai", pause });
      });
    }
    // The second one stands behind the bold word of wfs-11.
    for (const [n, start, pause] of [[12, "Chữ nghiêng", 0], [13, "Chữ đậm", 130]] as const) {
      await h.step(`wfs-${n}`, `Enter behind a bold word that was there, a word (${pause ? `a key every ${pause} ms` : "without a rest"})`, `The caret behind the bold word at the paragraph's end, Enter, "tiếp": the new paragraph's "tiếp" is bold on the page and in the file.`, async (s) => {
        const i = paraIndex(start);
        const text = paraText(i);
        const last = runs((await para(abs, start))!.el, "b").filter((r) => r.text).pop();
        s.must(!!last?.on, `the paragraph ends in bold ("${last?.text}")`);
        await clickText(i, Array.from(text).length);
        await enterBehindBold(s, abs, { above: text, typed: "", word: "tiếp", pause });
      });
    }

    /** Paragraphs no step has touched, which end plain; fixed before the first of them is typed in. */
    const spare = [...paragraphs()].filter(([i, t]) => i !== target && t.startsWith("Ứng viên")).map(([, t]) => t);
    for (const [n, pause] of [[14, 0], [15, 130]] as const) {
      await h.step(`wfs-${n}`, `Bold, Enter, a word (${pause ? `a key every ${pause} ms` : "without a rest"})`, `⌘B at the end of a plain paragraph, Enter without a letter, "hai": the new paragraph's "hai" is bold on the page and in the file.`, async (s) => {
        const text = spare[n - 14];
        const i = paraIndex(text);
        await reveal(i);
        await clickText(i, Array.from(text).length);
        await wordKey("b", { meta: true });
        await enterBehindBold(s, abs, { above: text, typed: "", word: "hai", pause });
        s.check(split(await para(abs, text), "b").on === "", "the paragraph above stays plain");
      });
    }

    await h.step("wfs-16", "Bold off, a word, Enter, a word", `The caret behind the bold word at the paragraph's end, ⌘B, " thường", Enter without a rest, "sau": the new paragraph's "sau" is plain on the page and in the file, like the word before the Enter.`, async (s) => {
      const i = paraIndex("Chữ nghiêng");
      const text = paraText(i);
      const last = runs((await para(abs, "Chữ nghiêng"))!.el, "b").filter((r) => r.text).pop();
      s.must(!!last?.on, `the paragraph ends in bold ("${last?.text}")`);
      await reveal(i);
      await clickText(i, Array.from(text).length);
      // The bar reads the format at the caret after a moment; ⌘B goes by it.
      await sleep(600);
      await wordKey("b", { meta: true });
      await enterBehindBold(s, abs, { above: `${text} thường`, typed: " thường", word: "sau", pause: 0, bold: false });
      const f = split(await para(abs, `${text} thường`), "b");
      s.check(f.off.endsWith(" thường") && !f.on.includes("thường"), `" thường" is plain in the file (bold: "${f.on}")`);
    });

    await h.step("wfs-17", "Bold, a word, the file closed at once", `⌘B at the end of a plain paragraph, " một", the file closed without a rest and opened again: " một" is there and bold, on the page and in the file.`, async (s) => {
      const text = spare[2];
      const i = paraIndex(text);
      await reveal(i);
      await clickText(i, Array.from(text).length);
      await wordKey("b", { meta: true });
      await typeText(" một");
      const t0 = performance.now();
      await closeFile(FILE);
      s.note(`its view was gone ${Math.round(performance.now() - t0)} ms after the last letter`);
      const f = await fileShowsBold(abs, text);
      s.check(f.on === " một" && f.off === text, `in the file only " một" is bold (bold: "${f.on}", not bold: "…${f.off.slice(-20)}")`);
      await openFromTree(FILE);
      await wordReady();
      await settled();
      const at = paraIndex(text);
      await reveal(at);
      await frames(4);
      s.check(paraText(at) === `${text} một`, `the page has the word ("…${paraText(at).slice(-20)}")`);
      const weights = paintedWeights(at, "một", true);
      s.check(weights.length > 0 && weights.every((w) => w >= 600), `on the painted page it is bold (weights: ${weights.join(", ") || "not found"})`);
      await verified(s, abs);
      await s.shot();
    });

    await h.step(LONG_STEP, "Enter behind text just formatted, 151 pages", `In a file of 151 pages, ${LONG_ROUNDS} times each: Enter behind a typed word, behind a word typed after ⌘B, and right after ⌘B; then "hai". From the key to the frame with the caret in the new paragraph, and from the "h" to the frame with the caret behind "hai".`, async (s) => {
      const long = `${abs.slice(0, abs.length - FILE.length)}${LONG}`;
      await openFromTree(LONG);
      await waitFor(() => (wordView().layout.value?.pageCount ?? 0) >= 140 && !wordView().layout.value!.partial, "151 pages laid out", 120_000);
      await settled();
      const took: Record<string, { enter: number[]; letters: number[] }> = {};
      for (let round = 0; round < LONG_ROUNDS; round++) {
        for (const [k, [name, press, typed]] of LONG_KINDS.entries()) {
          const at = await roomBehind(50 + round * LONG_KINDS.length + k);
          const r = await enterTimed(long, at, press, typed);
          const t = (took[name] ??= { enter: [], letters: [] });
          t.enter.push(r.enterMs);
          t.letters.push(r.lettersMs);
          s.check(r.on === (press ? "hai" : "") && r.off === (press ? "" : "hai"), `${name}, round ${round + 1}: "hai" is ${press ? "bold" : "plain"} in the file (bold: "${r.on}", not bold: "${r.off}")`);
        }
      }
      for (const [name, t] of Object.entries(took)) s.note(`${name}: Enter ${t.enter.join(", ")} ms (median ${stat(t.enter).p50}); letters ${t.letters.join(", ")} ms (median ${stat(t.letters).p50})`);
      h.metrics = { enterBehindFormat151Pages: took };
      await s.shot();
    });

    await h.step(HELD_STEP, "Enter behind text just made bold does not wait for the file, 151 pages", `In the file of 151 pages, the new pages kept back: a word, Enter, "hai" and Enter, "ba" without a rest, behind plain text and behind a word typed after ⌘B. The caret stands behind "ba" before any page comes, "hai" and "ba" are drawn as they will be, and both ways lay the pages out as often. Then ⌘Z until the text is gone and ⌘⇧Z as often.`, async (s) => {
      const long = `${abs.slice(0, abs.length - FILE.length)}${LONG}`;
      await openFromTree(LONG);
      await waitFor(() => (wordView().layout.value?.pageCount ?? 0) >= 140 && !wordView().layout.value!.partial, "151 pages laid out", 120_000);
      await settled();
      traceIpc();
      const laidOut: number[] = [];
      for (const [k, bold] of [false, true].entries()) {
        const name = bold ? "word under ⌘B" : "plain word";
        const at = await roomBehind(70 + k);
        const text = paraText(at);
        const was = bodyOf(await documentXml(long));
        await clickText(at, Array.from(text).length);
        await settled();
        const from = await waitFor(caretPt, "the caret behind the paragraph", 5000);
        const left = wordView().layout.value!.fragments.find((f) => f.paragraph === at)!.rect.x;
        let looks: Look[] = [];
        const t0 = performance.now();
        await withPagesHeld(app.layoutCommands, async () => {
          if (bold) await wordKey("b", { meta: true });
          await typeText(" một");
          fireKey("Enter");
          for (const ch of "hai") fireChar(ch);
          fireKey("Enter");
          for (const ch of "ba") fireChar(ch);
          // Two lines further down, or on the next page, and behind letters.
          await waitFor(() => {
            const c = caretPt();
            return !!c && (c.page > from.page || c.y > from.y + 20) && c.x > left + 5;
          }, `${name}: the caret behind "ba" with no new page`, 20_000);
          await frames(2);
          looks = patchLooks()?.filter((l) => l.ch.trim()) ?? [];
        });
        const drawn = looks.map((l) => l.ch).join("");
        s.check(drawn.endsWith("mộthaiba"), `${name}: drawn ahead of the pages ("…${drawn.slice(-12)}")`);
        s.check(looks.slice(-5).every((l) => l.bold === bold), `${name}: "hai" and "ba" are drawn ${bold ? "bold" : "plain"} (${looks.slice(-5).filter((l) => l.bold).length} of 5 letters bold)`);
        const read = async () => {
          const ps = bodyParas(await documentXml(long));
          const i = ps.findIndex((p) => p.text === `${text} một`);
          return i >= 0 && ps[i + 1]?.text === "hai" && ps[i + 2]?.text === "ba" ? [ps[i], ps[i + 1], ps[i + 2]].map((p) => split(p, "b").on) : null;
        };
        const on = await waitFor(read, `${name}: three paragraphs in the file`, 20_000);
        await settled();
        laidOut.push(callsIn(t0, performance.now()).filter((c) => app.layoutCommands.includes(c.cmd)).length);
        s.check(bold ? on[0].endsWith(" một") && !on[0].endsWith(`${text} một`) && on[1] === "hai" && on[2] === "ba" : !on.join(""), `${name}: bold in the file: "${on.map((t) => t.slice(-12)).join('", "')}"`);
        const done = bodyOf(await documentXml(long));
        let steps = 0;
        for (; steps < 10 && bodyOf(await documentXml(long)) !== was; steps++) {
          await wordKey("z", { meta: true });
          await settled();
        }
        s.check(bodyOf(await documentXml(long)) === was, `${name}: ${steps} times ⌘Z give the file back as it was`);
        for (let i = 0; i < steps; i++) {
          await wordKey("z", { meta: true, shift: true });
          await settled();
        }
        s.check(bodyOf(await documentXml(long)) === done, `${name}: ⌘⇧Z as often makes the same file again`);
        s.note(`${name}: pages laid out ${laidOut[k]} times, ${steps} steps back`);
      }
      s.check(laidOut[1] <= laidOut[0], `the pages are laid out no more often behind bold (${laidOut[1]}) than behind plain text (${laidOut[0]})`);
      await verified(s, long);
      await s.shot();
    });
  },
});

const LONG_ROUNDS = 3;
/** What stands before the Enter: its name, whether ⌘B is pressed, and the text typed then. */
const LONG_KINDS: Array<[name: string, press: boolean, typed: string]> = [
  ["plain word", false, " một"],
  ["word under ⌘B", true, " một"],
  ["⌘B alone", true, ""],
];

/** A paragraph of section `n` of the long file, on a painted page, whose last line has room for a word more: what is
 * typed there does not go to the next line, so a caret further down is in the new paragraph. */
async function roomBehind(n: number): Promise<number> {
  const v = wordView();
  for (let k = 1; k <= 6; k++) {
    const i = paraIndex(`Mục ${n}, đoạn ${k}:`);
    const frags = v.layout.value!.fragments.filter((f) => f.paragraph === i);
    const last = frags[frags.length - 1];
    v.el.querySelector<HTMLElement>('[data-testid="word-pages-body"]')!.scrollTop = v.tops.value[last.page] + (last.rect.y + last.rect.h) * v.scale.value - 300;
    await waitFor(() => viewPainted() && lastFill(i) !== null, `paragraph ${k} of section ${n} painted`, 15_000);
    if (lastFill(i)! < 0.7) return i;
  }
  throw new Error(`no paragraph of section ${n} has room in its last line`);
}

/** Behind paragraph `i`: ⌘B (`press`), `typed`, Enter without a rest and "hai" 100 ms later. */
async function enterTimed(abs: string, i: number, press: boolean, typed: string) {
  const text = paraText(i);
  await clickText(i, Array.from(text).length);
  await settled();
  const was = await waitFor(caretPt, "the caret behind the paragraph", 5000);
  const left = wordView().layout.value!.fragments.find((f) => f.paragraph === i)!.rect.x;
  const below = () => {
    const c = caretPt();
    return c && (c.page > was.page || (c.page === was.page && c.y > was.y + 8)) ? c : null;
  };
  if (press) await wordKey("b", { meta: true });
  if (typed) await typeText(typed);
  const t0 = performance.now();
  fireKey("Enter");
  const enter = shownWhen(() => !!below(), "the caret in the new paragraph", t0, 20_000);
  const letters = sleep(100).then(() => {
    const t1 = performance.now();
    for (const ch of "hai") fireChar(ch);
    return shownWhen(() => (below()?.x ?? 0) > left + 10, 'the caret behind "hai"', t1, 20_000);
  });
  const [enterMs, lettersMs] = await Promise.all([enter, letters]);
  const read = async () => {
    const ps = bodyParas(await documentXml(abs));
    const at = ps.findIndex((p) => p.text === text + typed);
    return at >= 0 && ps[at + 1]?.text === "hai" ? split(ps[at + 1], "b") : null;
  };
  await waitFor(read, '"hai" written as a paragraph of its own', 20_000);
  // A format that waits for typed text is written after a rest.
  if (press) await waitFor(async () => (await read())?.on === "hai", "its format written", 5000).catch(() => {});
  await settled();
  return { enterMs, lettersMs, ...((await read()) ?? { on: "", off: "" }) };
}

/** The weights the painted page has for `text`, one per glyph run of the line that is all of it (`last`: that ends in it). */
function paintedWeights(paragraph: number, text: string, last = false): number[] {
  const v = wordView();
  for (const page of new Set(v.layout.value!.fragments.filter((f) => f.paragraph === paragraph).map((f) => f.page))) {
    const lines = v.probe.lines(page)?.filter((l) => l.paragraph === paragraph) ?? [];
    const line = last ? lines[lines.length - 1] : lines[0];
    const list = v.lists.value.get(page) as DisplayList | undefined;
    if (!line || !list) continue;
    const of = list.items.filter((i): i is GlyphRunItem => i.kind === "glyphs" && text.includes(i.text.normalize("NFC").trim()) && i.y > line.top && i.y < line.bottom && !!i.text.trim());
    if (of.length) return of.map((i) => list.fonts[i.font]?.weight ?? 400);
  }
  return [];
}

/** Types `typed`, Enter and `word` at the caret: the new paragraph below `above` has to be bold wherever it is read
 * (`bold` false: plain). */
async function enterBehindBold(s: StepContext, abs: string, { above, typed, word, pause, bold = true }: { above: string; typed: string; word: string; pause: number; bold?: boolean }) {
  const rest = () => (pause ? sleep(pause) : Promise.resolve());
  for (const ch of Array.from(typed)) {
    await typeText(ch);
    await rest();
  }
  await wordKey("Enter");
  await rest();
  // Each frame that draws the whole word ahead of the page tells how.
  const drawn: boolean[] = [];
  const look = () => {
    const looks = patchLooks()?.filter((l) => l.ch.trim()) ?? [];
    const at = looks.map((l) => l.ch).join("").lastIndexOf(word);
    if (at >= 0) drawn.push(looks.slice(at, at + Array.from(word).length).every((l) => l.bold === bold));
  };
  for (const ch of Array.from(word)) {
    await typeText(ch);
    look();
    await rest();
  }
  // The word may be drawn only after a while, with nothing drawn before it: its Enter can wait for a format to be written.
  const landed = () => {
    const ps = [...paragraphs().values()].map((t) => t.normalize("NFC"));
    return !patchLooks() && ps[ps.indexOf(above.normalize("NFC")) + 1] === word;
  };
  for (const end = performance.now() + 10_000; !landed() && performance.now() < end; ) {
    look();
    await frames(1);
  }
  const below = async () => {
    const ps = bodyParas(await documentXml(abs));
    const at = ps.findIndex((p) => p.text === above);
    return at >= 0 && ps[at + 1]?.text === word ? ps[at + 1] : null;
  };
  await waitFor(below, `"${word}" written as a paragraph of its own below "${above}"`, 10_000);
  await wordIdle();
  // A format that waits for typed text is written after a rest.
  const right = (f: { on: string; off: string }) => (bold ? f.on === word && f.off === "" : f.on === "" && f.off === word);
  await waitFor(async () => right(split((await below()) ?? undefined, "b")), "its format written", 3000).catch(() => {});
  await wordIdle();
  await waitFor(() => !patchLooks(), "the new page painted", 10_000);
  await frames(4);
  const what = bold ? "bold" : "plain";
  const f = split((await below()) ?? undefined, "b");
  s.check(right(f), `in the file the new paragraph is ${what} (bold: "${f.on}", not bold: "${f.off}")`);
  const weights = paintedWeights(paraIndex(above) + 1, word);
  s.check(weights.length > 0 && weights.every((w) => w >= 600 === bold), `on the painted page "${word}" is ${what} (weights: ${weights.join(", ") || "not found"})`);
  s.check(drawn.length > 0 && drawn.every(Boolean), `drawn ahead of the page it is ${what} (${drawn.filter((b) => !b).length} of ${drawn.length} frames otherwise)`);
  await verified(s, abs);
  await s.shot();
}

/** The bold text of the paragraph starting with `start`, once the pending bold is written. */
async function fileShowsBold(abs: string, start: string) {
  return waitFor(async () => {
    const f = split(await para(abs, start), "b");
    return f.on ? f : null;
  }, "the pending bold written", 5000).catch(async () => split(await para(abs, start), "b"));
}

export default wordFormatSelect(LAYOUT_CALLS);
