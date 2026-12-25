/**
 * The Word editing sweep: how well ordinary editing works in
 * documents that look like real ones.
 *
 * Corpus: 24 synthetic Vietnamese business documents (`word-edit-*` fixtures, generated in code;
 * no files are committed). The first 16 mix constructs the
 * way real files do (notes, fields, links, content controls, tracked changes, tables, text boxes,
 * sections); the 7 fill the gaps: every list kind (bullets, decimal / letters / roman,
 * multi-level, restart and continue, style-linked numbering, lists in table cells), mixed
 * Vietnamese / CJK / emoji / NFD text, fields, hyperlinks and bookmarks, section / page / column
 * breaks, merged-cell tables, and paragraph and character styles.
 *
 * Actions: on each swept paragraph the keyboard clicks at the start, middle and end and
 * types "x" + Backspace, presses Enter in the middle and Backspace at the start of the new
 * paragraph to join, Delete at the end, replaces a selection in the middle and toggles bold on a
 * word; next to tracked changes it also deletes a selection into the next paragraph. After each action the test undoes until the text and the file's formatting are the
 * original's (a difference left is a restore error).
 *
 * Sampling: a document with at most CAP (default 20, `VITE_WEDIT_CAP`) body paragraphs is swept
 * whole. A longer one is sampled: first one paragraph of every distinct construct signature (so
 * each kind of paragraph is hit), then evenly spread paragraphs up to CAP. The choice is
 * deterministic. `VITE_WEDIT_CAP=0` sweeps every paragraph (a long run, for a nightly).
 *
 * Outcome of an action: done / refused-specific (a notice with the engine's sub-reason from the
 * dev-only `window.__ambaWordRefusals`) / refused-generic / nothing (silent) / error / invariant.
 * A done action is then checked on the file (`wordFormat.ts`): its paragraph styles and character
 * styles, and its lists (`numId`/`ilvl` and the rendered label by a reference counter) must be
 * what the action intends: unchanged for typing, Backspace, select-replace and bold; for Enter
 * and the join a paragraph is added or removed, with the same shape, and the labels before it
 * stay. A broken invariant is `invariant` with the cause `list-numPr`, `list-label`, `style-id`
 * or `paragraph-count`: red, never hidden. The same checks run after every undo.
 *
 * THE METRIC. score = done / all actions, as one number (`metrics.score`, percent with one
 * decimal). An action is "done" only when its intended effect happened, no notice was shown and
 * no invariant broke; refusals (specific or generic), silent edits, errors, restore errors and
 * invariant failures all count against it, so a refusal that is honest still lowers the score:
 * the number is "how much of ordinary editing works", not "how little is broken". The score
 * depends on the corpus and the sampling, so compare runs only with the same `metrics.corpus`
 * and `metrics.cap`. `metrics.summary` has the same number by action, by construct (a paragraph's
 * tags, so a table-cell list item counts under `table-cell` and `list`) and by document, and a
 * table of the failures by reason (count, documents, constructs, examples). A refused-specific
 * action is not a red paragraph; a silent, errored or invariant one is. Every action is a row of
 * `metrics.rows`; `run.mjs` appends the metrics to `qa-report/<scenario>/trend.jsonl`.
 *
 * Run it with `--verify-layout --timeout 21600`.
 */
import { byTestId, sleep, waitFor } from "../dom";
import { clickText, documentXml, forgetRefusals, paragraphs, refusals, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import { officeVerify, openFromTree, projectWith, zipPart } from "../files";
import { formatDiff, numberedStyles, paraProps, propsDiff, wordFormats, type Intent, type ParaProps, type WordFormats } from "../wordFormat";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";

/** The corpus: fixture names (`word-edit-<name>`), see `word_edit_docs.rs` and `word_edit_extra.rs`. */
const CORPUS = "WT1-24";
const DOCS = [
  "thong-bao-2cot",
  "bao-cao-tai-chinh",
  "hop-dong",
  "bien-ban-hop",
  "de-xuat-hinh-anh",
  "tai-lieu-ky-thuat",
  "cong-van",
  "ke-hoach-nhieu-muc",
  "ban-gop-y",
  "bang-long-nhau",
  "da-ngu-cjk",
  "bao-gia-truong",
  "thu-moi-mau",
  "luan-van-dai",
  "danh-muc-cong-viec",
  "don-nghi-phep",
  // The gaps.
  "danh-sach-moi-kieu",
  "bang-co-danh-sach",
  "viet-han-bieu-tuong",
  "truong-lien-ket-dau-trang",
  "ngat-trang-phan-cot",
  "bang-gop-o-phuc-tap",
  "kieu-doan-kieu-chu",
  // Tracked changes inside sentences.
  "thay-doi-theo-doi",
];
/** Paragraphs swept per document (see "Sampling" above); the cap and the document's size are logged. 0 = all. */
const ENV = (import.meta as unknown as { env?: Record<string, string> }).env ?? {};
const CAP = ENV.VITE_WEDIT_CAP === undefined || ENV.VITE_WEDIT_CAP === "" ? 20 : Number(ENV.VITE_WEDIT_CAP);
/** Optional comma list of corpus documents for a targeted run. */
const ONLY = (ENV.VITE_WEDIT_DOCS ?? "").split(",").filter(Boolean);
/** Optional comma list of paragraph indexes to sweep in those documents (replaces the sampling). */
const PARAS = (ENV.VITE_WEDIT_PARAS ?? "").split(",").filter(Boolean).map(Number);
/** Messages that do not say why. */
const GENERIC = new Set(["word_edit_refused_unsupported", "word_type_join_refused", "word_type_range_refused", "canvas_edit_failed"]);

type Result = "done" | "refused-specific" | "refused-generic" | "nothing" | "error" | "invariant";
interface Outcome {
  action: string;
  result: Result;
  key?: string;
  reason?: string;
  detail?: string;
}
interface Row extends Outcome {
  doc: string;
  p: number;
  text: string;
  tags: string[];
}

const cps = (s: string) => Array.from(s);
const NFC = (s: string) => s.normalize("NFC");
const texts = () => [...paragraphs()].sort((a, b) => a[0] - b[0]).map(([, text]) => NFC(text));

/** `now` around where it first differs from `was` (for the report). */
function around(now: string, was: string): string {
  const [a, b] = [cps(now), cps(was)];
  let i = 0;
  while (i < a.length && a[i] === b[i]) i++;
  return `${JSON.stringify(a.slice(Math.max(0, i - 12), i + 12).join(""))} at ${i} (was ${JSON.stringify(b.slice(Math.max(0, i - 12), i + 12).join(""))})`;
}

/** Runs `act`, waits for the writes, and tells what happened: `ok()` holds, or a notice was shown, or neither. */
async function attempt(action: string, ok: () => boolean | Promise<boolean>, act: () => Promise<void>): Promise<Outcome> {
  forgetRefusals();
  const before = texts();
  try {
    await act();
    await wordIdle(15_000);
  } catch (e) {
    return { action, result: "error", detail: String(e instanceof Error ? e.message : e).slice(0, 120) };
  }
  const done = await waitFor(
    async () => ((await ok()) ? "done" : refusals().some((e) => e.key) ? "refused" : null),
    "the edit",
    3500,
  ).then((r) => r === "done", () => false);
  const entries = refusals();
  const shown = entries.find((e) => e.key);
  const why = entries.find((e) => e.reason);
  if (done && !shown) return { action, result: "done" };
  const reason = why?.reason;
  const detail = why?.detail;
  if (shown) return { action, result: GENERIC.has(shown.key!) ? "refused-generic" : "refused-specific", key: shown.key, reason, detail };
  const all = texts();
  const k = all.findIndex((t, j) => t !== before[j]);
  const at = k < 0 ? before.length : k;
  const changed = k < 0 && all.length === before.length ? "no text changed" : `p${at} now ${around(all[at] ?? "", before[at] ?? "")}, ${all.length}/${before.length} paragraphs`;
  return { action, result: "nothing", reason, detail: detail ?? changed };
}

/** Scrolls the page holding `offset` of `paragraph` into view (only painted pages take clicks), then clicks. */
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

/** The document as opened: its texts, formatting and list / style properties. */
interface Base {
  texts: string[];
  fmt: WordFormats;
  props: ParaProps[];
}

/** What is not back yet: "" when the text, the lists and styles and the file's formatting (`wordFormat`) are the original's. */
async function notBack({ texts: orig, fmt, props }: Base, abs: string): Promise<string> {
  const now = texts();
  if (now.join("\n") !== orig.join("\n")) {
    const k = now.findIndex((t, j) => t !== orig[j]);
    const at = k < 0 ? orig.length : k;
    return `text p${at} ${JSON.stringify(now[at] ?? null)} (was ${JSON.stringify(orig[at] ?? null)}, ${now.length}/${orig.length} paragraphs)`;
  }
  const p = propsDiff(props, await paraProps(abs), "same");
  if (p) return p;
  const d = formatDiff(fmt, await wordFormats(abs));
  return d ? `format ${d}` : "";
}

/** Undoes until the text and the formatting are the original's; the difference left, or "". */
async function undoAll(base: Base, abs: string): Promise<string> {
  for (let k = 0; k < 6; k++) {
    if (!(await notBack(base, abs))) return "";
    await wordKey("z", { meta: true });
    await wordIdle(15_000);
  }
  return notBack(base, abs);
}

/** The construct tags of each layout paragraph, found by matching the layout text to the file's `w:p` in order. */
function tagParagraphs(xmls: string[], layout: string[], numbered: Set<string>): Array<{ tags: string[]; lastInContainer: boolean }> {
  const W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
  const key = (s: string) => NFC(s).replace(/[^\p{L}]/gu, "");
  // The body's paragraphs, then the notes' (the layout lists story paragraphs after the body);
  // a note paragraph's layout text starts with its mark's label ("1 ", "iv ").
  const ps = xmls.flatMap((xml) => {
    const doc = new DOMParser().parseFromString(xml, "application/xml");
    return Array.from(doc.getElementsByTagNameNS(W, "p"))
      .map((p) => {
        const parent = p.parentElement;
        const note = parent && /^(footnote|endnote)$/.test(parent.localName) ? parent.localName : "";
        return { p, note, sep: !!note && !!parent?.getAttributeNS(W, "type"), key: key(Array.from(p.getElementsByTagNameNS(W, "t")).map((t) => t.textContent ?? "").join("")) };
      })
      .filter((x) => !x.sep);
  });
  const same = (x: { key: string; note: string }, k: string) => x.key === k || (!!x.note && !!x.key && k.endsWith(x.key));
  const has = (p: Element, n: string) => p.getElementsByTagNameNS(W, n).length > 0;
  let at = 0;
  return layout.map((t) => {
    const k = key(t);
    let j = at;
    while (j < ps.length && !same(ps[j], k)) j++;
    if (j >= ps.length) return { tags: ["untagged"], lastInContainer: false };
    at = j + 1;
    const p = ps[j].p;
    const tags: string[] = [];
    const anc = (n: string) => {
      let c = 0;
      for (let e = p.parentElement; e; e = e.parentElement) if (e.namespaceURI === W && e.localName === n) c++;
      return c;
    };
    const pPr = Array.from(p.children).find((c) => c.localName === "pPr");
    if (pPr && Array.from(pPr.children).some((c) => c.localName === "sectPr")) tags.push("sectPr-in-pPr");
    if (pPr && Array.from(pPr.children).some((c) => c.localName === "numPr")) tags.push("list");
    const pStyle = pPr && Array.from(pPr.children).find((c) => c.localName === "pStyle")?.getAttributeNS(W, "val");
    if (pStyle && numbered.has(pStyle) && !tags.includes("list")) tags.push("list", "list-style");
    if (pStyle && !/^(ListParagraph|Title)$/.test(pStyle) && !numbered.has(pStyle)) tags.push("para-style");
    if (has(p, "rStyle")) tags.push("char-style");
    if (Array.from(p.getElementsByTagNameNS(W, "br")).some((b) => b.getAttributeNS(W, "type") === "page")) tags.push("page-break");
    if (Array.from(p.getElementsByTagNameNS(W, "br")).some((b) => b.getAttributeNS(W, "type") === "column")) tags.push("column-break");
    if (pPr && Array.from(pPr.children).some((c) => c.localName === "pageBreakBefore")) tags.push("page-break-before");
    const plain = Array.from(p.getElementsByTagNameNS(W, "t")).map((t) => t.textContent ?? "").join("");
    if (/[\u{10000}-\u{10FFFF}]/u.test(plain)) tags.push("astral");
    if (/\p{M}/u.test(plain.normalize("NFD")) && plain !== plain.normalize("NFC")) tags.push("combining");
    if (has(p, "footnoteReference")) tags.push("footnote-ref");
    if (has(p, "endnoteReference")) tags.push("endnote-ref");
    if (has(p, "fldChar") || has(p, "fldSimple")) tags.push("field");
    if (has(p, "hyperlink")) tags.push("hyperlink");
    if (anc("sdt") || has(p, "sdt")) tags.push("sdt");
    if (has(p, "bookmarkStart")) tags.push("bookmark");
    if (has(p, "commentRangeStart")) tags.push("comment");
    if (has(p, "ins") || has(p, "del") || has(p, "moveFrom") || has(p, "moveTo") || has(p, "rPrChange") || has(p, "pPrChange")) tags.push("tracked");
    if (has(p, "drawing")) tags.push(has(p, "anchor") ? "floating-drawing" : "inline-drawing");
    if (anc("txbxContent")) tags.push("in-text-box");
    if (has(p, "tab")) tags.push("tab");
    if (has(p, "ptab")) tags.push("ptab");
    if (has(p, "br")) tags.push("soft-break");
    if (has(p, "smartTag")) tags.push("smartTag");
    if (has(p, "ruby")) tags.push("ruby");
    if (anc("tc")) {
      tags.push(anc("tbl") > 1 ? "nested-table" : "table-cell");
      let cell: Element | null = p.parentElement;
      while (cell && !(cell.namespaceURI === W && cell.localName === "tc")) cell = cell.parentElement;
      const tcPr = cell && Array.from(cell.children).find((c) => c.localName === "tcPr");
      if (tcPr && Array.from(tcPr.children).some((c) => c.localName === "gridSpan" || c.localName === "vMerge")) tags.push("merged-cell");
    }
    if (/[぀-ヿ㐀-鿿가-힯]/u.test(t)) tags.push("cjk");
    if (!k && !t.trim()) tags.push("empty");
    if (ps[j].note) tags.push(ps[j].note);
    if (!tags.length) tags.push("plain");
    // A note's last paragraph is swept with Delete too: the view must say there is nothing to join.
    if (ps[j].note) return { tags, lastInContainer: false };
    const next = p.nextElementSibling;
    return { tags, lastInContainer: !next || next.localName !== "p" };
  });
}

/** `k` items of `xs` evenly spread, first and last included. */
const spread = <T>(xs: T[], k: number): T[] => (k >= xs.length ? xs : k <= 1 ? xs.slice(0, 1) : Array.from(new Set(Array.from({ length: k }, (_, i) => Math.round((i * (xs.length - 1)) / (k - 1))))).map((i) => xs[i]));

/**
 * Paragraph indexes to sweep (see "Sampling" in the header): all when there are at most CAP (or
 * CAP is 0); else one per distinct construct signature, then evenly spread ones up to CAP.
 */
function pick(all: number[], signature: (i: number) => string): number[] {
  if (!CAP || all.length <= CAP) return all;
  const seen = new Set<string>();
  const reps = all.filter((i) => !seen.has(signature(i)) && !!seen.add(signature(i)));
  if (reps.length >= CAP) return spread(reps, CAP);
  const rest = all.filter((i) => !reps.includes(i));
  return [...reps, ...spread(rest, CAP - reps.length)].sort((a, b) => a - b);
}

/** The parts a body or note paragraph's format change lands in. */
const storyXml = async (abs: string) => [await documentXml(abs), await zipPart(abs, "word/footnotes.xml"), await zipPart(abs, "word/endnotes.xml")].join("\n");

/** Header and footer paragraphs appear in the page layout too; their text is made by the corpus and they need the header edit mode (not swept here). */
const isHeaderFooter = (t: string) => /^(Công ty Hoàng Long, đầu trang|Chân trang) /u.test(t);

/** `across`: the next paragraph's layout id when a selection into it is deleted too (next to tracked changes). */
async function sweepParagraph(i0: number, id: number, base: Base, lastInContainer: boolean, abs: string, across?: number): Promise<Outcome[]> {
  const out: Outcome[] = [];
  const orig = base.texts;
  const t0 = orig[i0];
  const c0 = cps(t0);
  const n = c0.length;
  const here = () => texts()[i0] ?? "";
  // After each action: undo until the text and the formatting are back; a difference left is a restore error.
  const rejoin = async () => {
    const left = await undoAll(base, abs);
    if (!left) return;
    const after = out.filter((o) => !o.action.startsWith("restore")).map((o) => o.action).pop() ?? "?";
    const [kind, sub] = left.split(/[ :]/);
    out.push({ action: `restore(${after})`, result: "error", reason: `${kind === "format" ? `format-${sub}` : kind} after ${after}`, detail: `not back after undo: ${left}` });
  };
  // A done action is then checked on the file: styles and lists must be what the action intends (`propsDiff`).
  // The file may lag the layout by a write, so a paragraph-count mismatch is retried for a few seconds.
  const guard = async (a: Outcome, intent: Intent): Promise<Outcome> => {
    if (a.result !== "done") return a;
    let bad = "";
    for (let k = 0; k < 8; k++) {
      bad = propsDiff(base.props, await paraProps(abs), intent);
      if (!bad.startsWith("paragraph-count")) break;
      await sleep(400);
    }
    if (!bad) return a;
    const at = bad.indexOf(": ");
    return { action: a.action, result: "invariant", reason: bad.slice(0, at), detail: bad.slice(at + 2) };
  };
  // Type "x" at start / middle / end, then Backspace.
  for (const [where, at] of [["start", 0], ["middle", Math.floor(n / 2)], ["end", n]] as Array<[string, number]>) {
    if (where !== "start" && n < 2) continue;
    if (where === "end" && n === 0) continue;
    const typed = [...c0.slice(0, at), "x", ...c0.slice(at)].join("");
    const a = await attempt(`type@${where}`, () => here() === typed, async () => {
      await clickAt(id, at);
      await typeText("x");
    });
    out.push(await guard(a, "same"));
    if (a.result === "done") {
      await sleep(150);
      out.push(await guard(await attempt(`backspace@${where}`, () => here() === t0, () => wordKey("Backspace")), "same"));
    }
    await rejoin();
  }
  // Enter in the middle, Backspace at the start of the new paragraph to join (twice in a list).
  if (n >= 2) {
    const at = Math.floor(n / 2);
    const first = c0.slice(0, at).join("");
    const second = c0.slice(at).join("");
    const e = await attempt("enter", () => texts().length === orig.length + 1 && here() === first && texts()[i0 + 1] === second, async () => {
      await clickAt(id, at);
      await wordKey("Enter");
    });
    out.push(await guard(e, "split"));
    if (e.result === "done") {
      await sleep(150);
      let j = await attempt("join(backspace)", () => texts().length === orig.length && here() === t0, () => wordKey("Backspace"));
      if (j.result === "nothing" && texts()[i0 + 1] === second) j = await attempt("join(2nd backspace)", () => texts().length === orig.length && here() === t0, () => wordKey("Backspace"));
      out.push(await guard(j, "same"));
    }
    await rejoin();
  }
  // Delete at the end joins the next paragraph (not tested at a cell's end or the last paragraph).
  if (i0 + 1 < orig.length && !lastInContainer && !isHeaderFooter(orig[i0 + 1])) {
    const joined = t0 + orig[i0 + 1];
    // Joining across a section end merges the sections: the first one's headers and footers leave the layout, so only body paragraphs are counted.
    const bodyN = (all: string[]) => all.filter((t) => !isHeaderFooter(t)).length;
    out.push(await guard(await attempt("delete@end", () => bodyN(texts()) === bodyN(orig) - 1 && here() === joined, async () => {
      await clickAt(id, n);
      await wordKey("Delete");
    }), "join"));
    await rejoin();
  }
  // Select from the middle into the next paragraph's middle and delete it (the two join).
  const next = cps(orig[i0 + 1] ?? "");
  if (across !== undefined && n >= 2 && next.length >= 2) {
    const [a, b] = [Math.floor(n / 2), Math.floor(next.length / 2)];
    const joined = [...c0.slice(0, a), ...next.slice(b)].join("");
    out.push(await guard(await attempt("delete-across", () => texts().length === orig.length - 1 && here() === joined, async () => {
      await clickAt(id, a);
      await clickAt(across, b, true);
      await wordKey("Backspace");
    }), "join"));
    await rejoin();
  }
  // Select across the middle and replace it.
  if (n >= 6) {
    const a = Math.floor(n / 2) - 2;
    const want = [...c0.slice(0, a), "x", ...c0.slice(a + 4)].join("");
    out.push(await guard(await attempt("select+replace", () => here() === want, async () => {
      await clickAt(id, a);
      await clickAt(id, a + 4, true);
      await typeText("x");
    }), "same"));
    await rejoin();
  }
  // Bold on a word: the file's document.xml changes and no notice is shown.
  const m = /[\p{L}]{3,}/u.exec(t0);
  if (m) {
    const s = cps(t0.slice(0, m.index)).length;
    const e = s + cps(m[0]).length;
    const before = await storyXml(abs);
    out.push(await guard(await attempt("bold", async () => (await storyXml(abs)) !== before, async () => {
      await clickAt(id, s);
      await clickAt(id, e, true);
      await wordKey("b", { meta: true });
    }), "same"));
    await rejoin();
  }
  return out;
}

const show = (o: Outcome) => `${o.action}: ${o.result}${o.key ? ` ${o.key.replace(/^word_(edit_refused|type)_/, "")}` : ""}${o.reason ? ` [${o.reason}${o.detail ? `: ${o.detail}` : ""}]` : o.detail ? ` (${o.detail})` : ""}`;
/** Red: silent, errored or a broken invariant. A generic notice with an engine reason is a known-fail, a specific notice is fine. */
const red = (o: Outcome) => o.result === "nothing" || o.result === "error" || o.result === "invariant" || (o.result === "refused-generic" && !o.reason);

interface Reason {
  count: number;
  results: Record<string, number>;
  docs: Record<string, number>;
  constructs: Record<string, number>;
  actions: Record<string, number>;
  examples: string[];
}

function summarize(rows: Row[], caps: Array<{ doc: string; paragraphs: number; swept: number }>) {
  const byResult: Record<string, number> = {};
  const byAction: Record<string, Record<string, number>> = {};
  const reasons: Record<string, Reason> = {};
  for (const r of rows) {
    byResult[r.result] = (byResult[r.result] ?? 0) + 1;
    (byAction[r.action.replace(/\(.*$/, "")] ??= {})[r.result] = ((byAction[r.action.replace(/\(.*$/, "")] ?? {})[r.result] ?? 0) + 1;
    if (r.result === "done") continue;
    const k = `${r.result} | ${r.key?.replace(/^word_(edit_refused|type)_/, "") ?? "(no notice)"} | ${r.reason ?? "-"}${r.reason && r.detail && !r.action.startsWith("restore") ? `:${r.detail}` : ""}`;
    const e = (reasons[k] ??= { count: 0, results: {}, docs: {}, constructs: {}, actions: {}, examples: [] });
    e.count++;
    e.docs[r.doc] = (e.docs[r.doc] ?? 0) + 1;
    e.actions[r.action] = (e.actions[r.action] ?? 0) + 1;
    for (const t of r.tags) e.constructs[t] = (e.constructs[t] ?? 0) + 1;
    if (e.examples.length < 3) e.examples.push(`${r.doc} p${r.p} ${r.action}: ${JSON.stringify(cps(r.text).slice(0, 40).join(""))}${r.action.startsWith("restore") ? ` — ${r.detail?.slice(0, 300)}` : ""}`);
  }
  const total = rows.length;
  const top = (o: Record<string, number>) => Object.entries(o).sort((a, b) => b[1] - a[1]).slice(0, 4).map(([k, v]) => `${k}×${v}`).join(", ");
  const table = Object.entries(reasons)
    .sort((a, b) => b[1].count - a[1].count)
    .map(([reason, e]) => ({ reason, count: e.count, actions: top(e.actions), topConstructs: top(e.constructs), docs: top(e.docs), examples: e.examples }));
  const score = percent(byResult.done ?? 0, total);
  return { score, done: byResult.done ?? 0, total, doneRate: score, byResult, byAction, byActionScore: breakdown(rows, (r) => [r.action.replace(/\(.*$/, "")]), byConstruct: breakdown(rows, (r) => r.tags), byDoc: breakdown(rows, (r) => [r.doc]), caps, table };
}

const percent = (done: number, total: number) => (total ? Math.round((1000 * done) / total) / 10 : 0);

/** done / total per group (a row counts once in each group `keys` names), the biggest groups first. */
function breakdown(rows: Row[], keys: (r: Row) => string[]): Record<string, { done: number; total: number; percent: number }> {
  const g: Record<string, { done: number; total: number }> = {};
  for (const r of rows) {
    for (const k of new Set(keys(r))) {
      const e = (g[k] ??= { done: 0, total: 0 });
      e.total++;
      if (r.result === "done") e.done++;
    }
  }
  return Object.fromEntries(Object.entries(g).sort((a, b) => b[1].total - a[1].total).map(([k, v]) => [k, { ...v, percent: percent(v.done, v.total) }]));
}

const scenario: Scenario = {
  ref: "w3-edit-sweep",
  title: "Word editing sweep: ordinary edits on a corpus of realistic documents",
  async run(h: Harness) {
    h.stepDeadlineMs = 1_500_000;
    const rows: Row[] = [];
    const caps: Array<{ doc: string; paragraphs: number; swept: number }> = [];
    h.metrics = { corpus: CORPUS, cap: CAP, score: 0, rows, summary: summarize(rows, caps) };
    const publish = () => {
      const summary = summarize(rows, caps);
      Object.assign(h.metrics as object, { summary, score: summary.score, done: summary.done, total: summary.total });
    };
    let dir = "";
    const first = await h.step("wes-0", "Create the corpus project", `The ${DOCS.length} corpus documents are written and pass the Office verifier.`, async (s) => {
      const p = await projectWith(h, "Word Edit QA", DOCS.map((d) => [`word-edit-${d}`, `desk/${d}.docx`] as [string, string]));
      dir = p.abs("desk");
      for (const d of DOCS) {
        const v = await officeVerify(`${dir}/${d}.docx`);
        s.check(!v.problems.length, `${d} passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
      }
    });
    if (!first) return;
    for (const d of DOCS.filter((x) => !ONLY.length || ONLY.includes(x))) {
      await h.step(`wes-${d}`, d, `Type, Enter, join, Delete, select-replace and bold on the paragraphs of ${d}.`, async (s: StepContext) => {
        const abs = `${dir}/${d}.docx`;
        await openFromTree(`desk/${d}.docx`);
        await wordReady();
        await sleep(400);
        const orig = texts();
        const base: Base = { texts: orig, fmt: await wordFormats(abs), props: await paraProps(abs) };
        const ids = [...paragraphs().keys()].sort((a, b) => a - b);
        const parts = [await documentXml(abs), await zipPart(abs, "word/footnotes.xml"), await zipPart(abs, "word/endnotes.xml")];
        const tagged = tagParagraphs(parts.filter((x): x is string => !!x), orig, await numberedStyles(abs));
        const body = orig.map((_, i) => i).filter((i) => !isHeaderFooter(orig[i]));
        const chosen = PARAS.length ? body.filter((i) => PARAS.includes(i)) : pick(body, (i) => (tagged[i]?.tags ?? ["untagged"]).join("+"));
        caps.push({ doc: d, paragraphs: body.length, swept: chosen.length });
        s.note(`${d}: ${body.length} body paragraphs (${orig.length - body.length} header/footer skipped), swept ${chosen.length} (cap ${CAP || "none"})`);
        let fail = 0;
        for (const i0 of chosen) {
          const nearTracked = [i0, i0 + 1].some((i) => tagged[i]?.tags.includes("tracked"));
          const across = !tagged[i0]?.lastInContainer && i0 + 1 < orig.length && !isHeaderFooter(orig[i0 + 1]) && nearTracked ? ids[i0 + 1] : undefined;
          const outcomes = await sweepParagraph(i0, ids[i0], base, tagged[i0]?.lastInContainer ?? false, abs, across);
          const tags = tagged[i0]?.tags ?? ["untagged"];
          for (const o of outcomes) rows.push({ ...o, doc: d, p: i0, text: orig[i0], tags });
          const bad = outcomes.filter(red);
          const known = outcomes.filter((o) => o.result !== "done" && !red(o));
          if (bad.length) fail++;
          const label = `p${i0} [${tags.join(",")}] ${JSON.stringify(cps(orig[i0]).slice(0, 28).join(""))}`;
          s.check(!bad.length, bad.length ? `${label} ${bad.map(show).join(" · ")}` : `${label} ok${known.length ? ` (refused: ${known.map(show).join(" · ")})` : ""}`);
          const left = await notBack(base, abs);
          if (left) {
            s.note(`${d}: p${i0} left the document changed; stopping this document`);
            s.check(false, `${label} the document is not back to the original: ${left}`);
            break;
          }
        }
        const v = await officeVerify(abs);
        s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
        s.note(`${d}: ${fail} of ${chosen.length} paragraphs red`);
        publish();
        await s.shot();
      });
    }
    publish();
  },
};

export default scenario;
