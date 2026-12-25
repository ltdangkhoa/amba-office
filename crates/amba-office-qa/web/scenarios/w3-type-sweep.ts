/**
 * The Word typing sweep: why Word refuses input, construct by construct. The synthetic
 * `word-sweep-docx` holds one paragraph per real-world construct (`[Kxx] Trước nghiêng
 * <construct> sau cùng.`); for each, the
 * keyboard clicks at the start, right before and right after the construct and at the end,
 * types "x" and takes it back with Backspace, replaces a selection across a run boundary, and
 * presses Enter before the construct and Backspace to join again. Three documents of the repo's
 * corpus get a sample of the same. Every outcome is recorded: done (the layout read back from
 * the file shows it), refused with the notice shown and the editor's sub-reason (the dev-only
 * `window.__ambaWordRefusals` log), or nothing happened.
 * A step passes when each action is done or refused with a specific message (not the generic
 * "can't edit this paragraph here yet") and the file passes the Office verifier.
 * The table goes to `metrics.rows` (and the step notes).
 */
import { byTestId, sleep, waitFor } from "../dom";
import { officeVerify, openFromTree, projectWith } from "../files";
import type { Harness, StepContext } from "../harness";
import { clickText, forgetRefusals, paragraphs, paraText, refusals, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const FILE = "desk/Quet go chu.docx";
const CORPUS: Array<[kind: string, rel: string]> = [
  ["corpus-nda-docx", "desk/NDA mau.docx"],
  ["corpus-psa-docx", "desk/PSA mau.docx"],
  ["corpus-contract-docx", "desk/Hop dong.docx"],
];
const HEAD = "[K00] Trước nghiêng ";
/** Messages that do not say why: the target is that none of them is shown. */
const GENERIC = new Set(["word_edit_refused_unsupported", "word_type_join_refused", "word_type_range_refused", "canvas_edit_failed"]);

/** The constructs: label → what it holds. */
const CONSTRUCTS: Array<[string, string]> = [
  ["K01", "fldSimple PAGE"],
  ["K02", "fldSimple DATE"],
  ["K03", "complex field HYPERLINK"],
  ["K04", "complex field REF"],
  ["K05", "complex field over several runs"],
  ["K06", "complex field DATE"],
  ["K07", "TOC entry (link + tab + PAGEREF)"],
  ["K08", "inline sdt, plain text"],
  ["K09", "inline sdt, rich text"],
  ["K10", "inline sdt, drop-down list"],
  ["K11", "block sdt (rich text)"],
  ["K12", "block sdt in a table cell"],
  ["K13", "inline sdt in a table cell"],
  ["K14", "hyperlink, external"],
  ["K15", "hyperlink, internal (anchor)"],
  ["K16", "smartTag"],
  ["K17", "customXml (inline)"],
  ["K18", "bookmark around a run"],
  ["K19", "proofErr around a run"],
  ["K20", "permStart/permEnd"],
  ["K21", "comment range + reference"],
  ["K22", "footnote reference"],
  ["K23", "endnote reference"],
  ["K24", "tracked insertion"],
  ["K25", "tracked deletion"],
  ["K26", "tracked move (from/to)"],
  ["K27", "rPrChange"],
  ["K28", "pPrChange"],
  ["K29", "w:tab"],
  ["K30", "w:br (line break)"],
  ["K31", "w:cr"],
  ["K32", "w:softHyphen"],
  ["K33", "w:noBreakHyphen"],
  ["K34", "w:sym"],
  ["K35", "w:ptab"],
  ["K36", "inline picture"],
  ["K37", "anchored text box"],
  ["K38", "paragraph inside a text box"],
  ["K39", "mc:AlternateContent anchored box"],
  ["K40", "m:oMath"],
  ["K41", "w:ruby"],
  ["K42", "w:dir RTL"],
  ["K43", "w:bdo"],
  ["K44", "empty paragraph (pPr only)"],
  ["K45", "paragraph with only lastRenderedPageBreak"],
  ["K46", "section-break paragraph (sectPr in pPr)"],
  ["K47", "paragraph in a nested table"],
  ["K48", "table cell with vMerge"],
  ["K49", "list paragraph"],
  ["K50", "very long paragraph"],
  ["K51", "decomposed Vietnamese"],
  ["K52", "Word-saved run pattern (rsid, proofErr)"],
  ["K53", "hidden text (vanish)"],
  ["K54", "field nested in a field's instruction"],
];

interface Outcome {
  action: string;
  result: "done" | "refused" | "nothing" | "error";
  key?: string;
  reason?: string;
  detail?: string;
}

const cps = (s: string) => Array.from(s);
const NFC = (s: string) => s.normalize("NFC");

/** The layout paragraph whose text holds `label` (null when there is none). */
function find(label: string): number | null {
  if (!wordView().layout.value) return null;
  for (const [i, text] of paragraphs()) if (text.includes(`[${label}]`)) return i;
  return null;
}

/** Runs `act`, waits for the writes, and tells what happened: the text the layout shows for
 * paragraph `at()` is `want`, or a notice was shown, or neither. */
async function attempt(action: string, at: () => number | null, want: (t: string) => boolean, act: () => Promise<void>): Promise<Outcome> {
  forgetRefusals();
  const before = new Map([...paragraphs()].map(([i, text]) => [i, NFC(text)]));
  try {
    await act();
    await wordIdle(15_000);
  } catch (e) {
    return { action, result: "error", detail: String(e instanceof Error ? e.message : e).slice(0, 160) };
  }
  const done = await waitFor(() => {
    const i = at();
    if (i !== null && want(NFC(paraText(i)))) return "done";
    return refusals().some((e) => e.key) ? "refused" : null;
  }, "the edit in the layout", 4000).then((r) => r === "done", () => false);
  const entries = refusals();
  const shown = entries.find((e) => e.key);
  const why = entries.find((e) => e.reason);
  if (done && !shown) return { action, result: "done" };
  if (shown || why) return { action, result: "refused", key: shown?.key, reason: why?.reason, detail: why?.detail };
  // Where the text went instead (a caret placed at another offset, or no change).
  const i = at();
  const got = i === null ? "(paragraph not found)" : NFC(paraText(i));
  const changed = [...paragraphs()].filter(([k, text]) => before.get(k) !== NFC(text)).map(([k, text]) => `p${k}=${JSON.stringify(cps(NFC(text)).slice(0, 50).join(""))}`);
  return { action, result: "nothing", detail: `at p${i}: ${JSON.stringify(cps(got).slice(0, 60).join(""))}; changed: ${changed.slice(0, 3).join(", ") || "none"}` };
}

/** Scrolls the page holding code point `offset` of `paragraph` into view (only painted pages
 * take clicks), then clicks there. */
async function clickAt(paragraph: number, offset: number, shift = false): Promise<void> {
  const v = wordView();
  const frags = (v.layout.value?.fragments ?? []).filter((f) => f.paragraph === paragraph);
  const f = frags.find((x) => offset >= x.start && offset <= x.end) ?? frags[0];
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
  await clickText(paragraph, offset, shift);
}

const good = (o: Outcome) => o.result === "done" || (o.result === "refused" && !!o.key && !GENERIC.has(o.key));
const show = (o: Outcome) => (o.result === "done" ? `${o.action}: ok` : `${o.action}: ${o.result}${o.key ? ` ${o.key.replace(/^word_(edit_refused|type)_/, "")}` : ""}${o.reason ? ` [${o.reason}${o.detail ? `: ${o.detail}` : ""}]` : ""}`);

/** Types "x" at `offset` of the paragraph holding `label` (or the one after it with `next`), then Backspace. */
async function typeAndBack(where: string, locate: () => number | null, offset: (t: string[]) => number): Promise<Outcome[]> {
  const i0 = locate();
  if (i0 === null) return [{ action: `type@${where}`, result: "error", detail: "paragraph not found" }];
  const t0 = NFC(paraText(i0));
  const at = offset(cps(t0));
  const typed = [...cps(t0).slice(0, at), "x", ...cps(t0).slice(at)].join("");
  const out: Outcome[] = [];
  const a = await attempt(`type@${where}`, locate, (t) => t === typed, async () => {
    await clickAt(i0, at);
    await typeText("x");
  });
  out.push(a);
  if (a.result === "done") {
    await sleep(150);
    out.push(await attempt(`backspace@${where}`, locate, (t) => t === t0, () => wordKey("Backspace")));
  }
  return out;
}

/** Replaces the two characters on either side of the run boundary after "Trước " with "x". */
async function selectAcross(locate: () => number | null): Promise<Outcome[]> {
  const i0 = locate();
  if (i0 === null) return [];
  const t0 = cps(NFC(paraText(i0)));
  const b = cps("[K00] Trước ").length;
  if (t0.join("").slice(0, HEAD.length).replace(/K\d\d/, "K00") !== HEAD) return [];
  const want = [...t0.slice(0, b - 2), "x", ...t0.slice(b + 2)].join("");
  const o = await attempt("select+type", locate, (t) => t === want, async () => {
    await clickAt(i0, b - 2);
    await clickAt(i0, b + 2, true);
    await typeText("x");
  });
  if (o.result === "done") {
    await wordKey("z", { meta: true });
    await wordIdle(15_000);
  }
  return [o];
}

/** Enter at `offset`, then Backspace at the second part's start to join the two again. */
async function enterAndJoin(locate: () => number | null, offset: (t: string[]) => number): Promise<Outcome[]> {
  const i0 = locate();
  if (i0 === null) return [];
  const t0 = cps(NFC(paraText(i0)));
  const at = offset(t0);
  const first = t0.slice(0, at).join("");
  const second = t0.slice(at).join("");
  const out: Outcome[] = [];
  const e = await attempt("enter", () => i0, (t) => t === first && NFC(paraText(i0 + 1)) === second, async () => {
    await clickAt(i0, at);
    await wordKey("Enter");
  });
  out.push(e);
  if (e.result === "done") {
    await sleep(150);
    let j = await attempt("join(backspace)", () => i0, (t) => t === t0.join(""), () => wordKey("Backspace"));
    // In a list the first Backspace takes the item's marker off (as in Word); the second joins.
    if (j.result === "nothing" && NFC(paraText(i0 + 1)) === second) {
      j = await attempt("join(2nd backspace)", () => i0, (t) => t === t0.join(""), () => wordKey("Backspace"));
    }
    out.push(j);
    if (j.result !== "done") {
      await wordKey("z", { meta: true });
      await wordIdle(15_000);
    }
  }
  return out;
}

/** Offsets of a construct paragraph: start, before the construct, after it, end. */
function places(t: string[]): Array<[string, number]> {
  const s = t.join("");
  const before = s.indexOf("nghiêng ");
  const after = s.lastIndexOf(" sau cùng.");
  const out: Array<[string, number]> = [["start", 0]];
  if (before >= 0) out.push(["before", cps(s.slice(0, before + "nghiêng ".length)).length]);
  if (after >= 0) out.push(["after", cps(s.slice(0, after)).length]);
  else out.push(["middle", Math.floor(t.length / 2)]);
  out.push(["end", t.length]);
  return out.filter(([, n], k, all) => all.findIndex(([, m]) => m === n) === k);
}

interface Row {
  label: string;
  what: string;
  outcomes: Outcome[];
  verified: boolean;
}

async function sweepOne(s: StepContext, abs: string, label: string, what: string, rows: Row[]) {
  const empty = label === "K44" || label === "K45";
  const locate = empty ? () => { const i = find(label); return i === null ? null : i + 1; } : () => find(label);
  const outcomes: Outcome[] = [];
  const i = locate();
  if (i === null) {
    outcomes.push({ action: "find", result: "error", detail: "not in the layout" });
  } else if (empty) {
    outcomes.push(...(await typeAndBack("empty", locate, () => 0)));
    outcomes.push(...(await enterAndJoin(locate, () => 0)));
  } else {
    for (const [where, n] of places(cps(NFC(paraText(i))))) {
      outcomes.push(...(await typeAndBack(where, locate, (t) => Math.min(n, t.length))));
    }
    outcomes.push(...(await selectAcross(locate)));
    outcomes.push(...(await enterAndJoin(locate, (t) => {
      const before = places(t).find(([w]) => w === "before");
      return before ? before[1] : Math.floor(t.length / 2);
    })));
  }
  const v = await officeVerify(abs);
  rows.push({ label, what, outcomes, verified: !v.problems.length });
  for (const o of outcomes) s.check(good(o), `${label} ${show(o)}`);
  s.check(!v.problems.length, `${label} the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
  s.note(`${label} ${what}: ${outcomes.map(show).join(" · ")}`);
}

const scenario: Scenario = {
  ref: "w3-type-sweep",
  title: "Word typing sweep: refusals by construct",
  async run(h: Harness) {
    h.stepDeadlineMs = 240_000;
    const rows: Row[] = [];
    const corpusRows: Row[] = [];
    h.metrics = { rows, corpusRows };
    let abs = "";
    const opened = await h.step("wts-0", "Open the sweep corpus", "The stress corpus opens in the Word page view and every construct paragraph is laid out.", async (s) => {
      const p = await projectWith(h, "Word Sweep QA", [["word-sweep-docx", FILE], ...CORPUS]);
      abs = p.abs(FILE);
      await openFromTree(FILE);
      await wordReady();
      const missing = CONSTRUCTS.filter(([l]) => find(l) === null).map(([l]) => l);
      s.check(missing.length === 0, `every construct is in the layout${missing.length ? ` (missing: ${missing.join(", ")})` : ""}`);
      const v = await officeVerify(abs);
      s.must(!v.problems.length, `the corpus passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
      await s.shot();
    });
    if (!opened) return;
    for (const [label, what] of CONSTRUCTS) {
      await h.step(`wts-${label}`, what, `Type, Backspace, select across runs and Enter around: ${what}.`, (s) => sweepOne(s, abs, label, what, rows));
    }
    for (const [, rel] of CORPUS) {
      await h.step(`wts-${rel.replace(/\W+/g, "-")}`, `Corpus: ${rel}`, "A sample of the document's paragraphs: type in the middle and Backspace, Enter and join.", async (s) => {
        const p = `${abs.slice(0, abs.length - FILE.length)}${rel}`;
        await openFromTree(rel);
        await wordReady();
        await sleep(300);
        const texts = [...paragraphs().entries()].filter(([, t]) => cps(t.trim()).length >= 12);
        const step = Math.max(1, Math.floor(texts.length / 8));
        const pick = texts.filter((_, k) => k % step === 0).slice(0, 8);
        for (const [idx, t] of pick) {
          // Shorter than half the text: the "x" typed in the middle never lands inside it.
          const head = cps(NFC(t)).slice(0, Math.min(24, Math.floor(cps(t).length / 2))).join("");
          const locate = () => {
            // The nearest paragraph with that start (several may share it).
            let best: number | null = null;
            for (const [i, q] of paragraphs()) if (NFC(q).startsWith(head) && (best === null || Math.abs(i - idx) < Math.abs(best - idx))) best = i;
            return best;
          };
          const outcomes = [...(await typeAndBack("middle", locate, (c) => Math.floor(c.length / 2))), ...(await enterAndJoin(locate, (c) => Math.floor(c.length / 2)))];
          for (const o of outcomes) s.check(good(o), `p${idx} ${show(o)}`);
          corpusRows.push({ label: `${rel} p${idx}`, what: head, outcomes, verified: true });
          s.note(`p${idx} "${head}…": ${outcomes.map(show).join(" · ")}`);
        }
        const v = await officeVerify(p);
        s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
        await s.shot();
      });
    }
  },
};

export default scenario;
