/**
 * ⌘V of text with two or more lines in the Word page view: the lines are read from the
 * clipboard (`pasteLines`: plain text, or HTML with bold, italic and underline per run) and
 * written as one edit (`docx_paste_paragraphs`), so one ⌘Z undoes the whole paste. The first
 * line joins the caret's paragraph, each further line is a paragraph with its properties, a
 * selection is replaced. Where typing is refused the paste is refused with the same notice.
 */
import type { DocxPageLayout, DocxPasteResult, DocxPasteRun } from "./types";
import { placed, samePlace } from "./placedEdit";
import type { Aim } from "./caretAim";
import type { OwnChange } from "./ownTrail";
import { caretToOffset } from "./paraOffset";
import { logWordRefusal } from "./refusalLog";
import type { HeldReason, Refusal, TypingHeld } from "./typingHeld";
import { addressOf, storyKey, targetArgs } from "./storyTarget";
import { cpLength, cpSlice, pasteText, touchesField, utf16ToCp, writableText } from "./typingModel";
import type { KeySpot, TypedKey } from "./typedKeys";
import type { Session, TypingCore } from "./typingSession";
import { changedSpan } from "./textChange";
import { ownCopy, withoutNumbers } from "./copiedList";

/** Most lines and characters one paste may hold. */
export const MAX_PASTE_LINES = 200;
export const MAX_PASTE_CHARS = 100_000;

export type PasteLine = DocxPasteRun[];

const BLOCKS = new Set(["P", "DIV", "LI", "UL", "OL", "H1", "H2", "H3", "H4", "H5", "H6", "TR", "TABLE", "BLOCKQUOTE", "PRE", "SECTION", "ARTICLE"]);
const SKIPPED = new Set(["STYLE", "SCRIPT", "HEAD", "META", "TITLE"]);

interface Marks {
  bold: boolean;
  italic: boolean;
  underline: boolean;
}

function marksOf(el: HTMLElement, m: Marks): Marks {
  const s = el.style;
  const weight = s.fontWeight;
  return {
    bold: m.bold || el.tagName === "B" || el.tagName === "STRONG" || weight === "bold" || Number(weight) >= 600,
    italic: m.italic || el.tagName === "I" || el.tagName === "EM" || s.fontStyle === "italic",
    underline: m.underline || el.tagName === "U" || (s.textDecorationLine || s.textDecoration).includes("underline"),
  };
}

/** The lines of a clipboard's HTML: block elements and `<br>` end a line; only bold, italic and underline are kept. */
export function htmlLines(html: string): PasteLine[] {
  const body = new DOMParser().parseFromString(html, "text/html").body;
  const lines: PasteLine[] = [];
  let cur: PasteLine | null = null;
  let ended = false;
  const push = (text: string, m: Marks) => {
    if (ended || !cur) {
      cur = [];
      lines.push(cur);
      ended = false;
    }
    const last = cur[cur.length - 1];
    if (last && !!last.bold === m.bold && !!last.italic === m.italic && !!last.underline === m.underline) last.text += text;
    else cur.push({ text, ...m });
  };
  const walk = (n: Node, m: Marks, pre: boolean) => {
    if (n.nodeType === Node.TEXT_NODE) {
      let t = writableText((n.textContent ?? "").replace(/\r\n?/g, "\n"));
      if (!pre) t = t.replace(/[ \t\r\n]+/g, " ");
      if (!pre && (ended || !cur || !cur.length)) t = t.replace(/^ /, "");
      if (t) push(t, m);
      return;
    }
    if (!(n instanceof HTMLElement) || SKIPPED.has(n.tagName)) return;
    if (n.tagName === "BR") {
      if (!cur || ended) push("", m);
      cur = null;
      return;
    }
    const block = BLOCKS.has(n.tagName);
    if (block) ended = true;
    const inner = marksOf(n, m);
    n.childNodes.forEach((c) => walk(c, inner, pre || n.tagName === "PRE"));
    if (block) ended = true;
  };
  body.childNodes.forEach((c) => walk(c, { bold: false, italic: false, underline: false }, false));
  for (const l of lines) {
    const last = l[l.length - 1];
    if (last) last.text = last.text.replace(/ $/, "");
  }
  return lines.map((l) => l.filter((r) => r.text));
}

/** The lines of plain clipboard text (a trailing line break dropped, unless `whole`; tabs kept). */
export function plainLines(raw: string, whole = false): PasteLine[] {
  const { text } = pasteText(raw.replace(/[\u2028\u2029]/g, "\n"), whole);
  return text.split("\n").map((t) => (t ? [{ text: t }] : []));
}

/** The lines to paste: the HTML's when it has two or more, else the plain text's. */
export function pasteLines(plain: string, html = ""): PasteLine[] {
  const rich = html ? htmlLines(html) : [];
  return rich.length >= 2 ? rich : plainLines(plain);
}

const textOf = (l: PasteLine) => l.map((r) => r.text).join("");

interface PasteEnd {
  paragraph: number;
  offset: number;
  text: string;
}

/** Writes `lines` over `from`..`to`, places of `l`, as one undo step, the caret then after them; false when refused. */
async function writeLines(core: Pick<TypingCore, "o" | "ed">, tried: TypingCore["tried"], l: DocxPageLayout | null, from: PasteEnd, to: PasteEnd, lines: PasteLine[]): Promise<boolean> {
  const { ed } = core;
  const at = addressOf(l, from.paragraph);
  const span = { from: at.paragraph, fromText: from.text, fromOffset: from.offset, to: addressOf(l, to.paragraph).paragraph, toText: to.text, toOffset: to.offset };
  const caret = { paragraph: from.paragraph + lines.length - 1, offset: cpLength(textOf(lines[lines.length - 1])) };
  const outer = { head: from.offset, tail: cpLength(to.text) - to.offset };
  const done: OwnChange = { kind: "lines", paragraph: from.paragraph, last: to.paragraph, count: lines.length, first: cpSlice(from.text, 0, from.offset) + textOf(lines[0]), end: textOf(lines[lines.length - 1]) + cpSlice(to.text, to.offset), ...outer, was: { first: from.text, end: to.text } };
  const write = () => ed.writeOwner<DocxPasteResult>(placed([from.paragraph, to.paragraph], (host, base) => host.pasteParagraphs(span, lines, base, ...targetArgs(at))), () => caret, false, false, undefined, () => done);
  const res = await tried(write);
  if (res?.revisionId) ed.push({ kind: "owner", again: write, revisionId: res.revisionId });
  return !!res;
}

/** Whether what was typed in `s` makes new paragraphs; a line break the paragraph had is part of its text. */
export function makesParagraphs(s: Session): boolean {
  const { from, to } = changedSpan(s.saved, s.text, s.caret);
  return cpSlice(s.text, from, to).includes("\n");
}

/** Writes the text of `s`, which has line breaks, into its paragraph: only what changed. */
export function saveLines(core: Pick<TypingCore, "o" | "ed">, tried: TypingCore["tried"], s: Session): Promise<boolean> {
  const { from, to, oldTo } = changedSpan(s.saved, s.text, s.caret);
  const lines = cpSlice(s.text, from, to).split("\n").map((t) => (t ? [{ text: t }] : []));
  const end = (offset: number) => ({ paragraph: s.paragraph, offset, text: s.saved });
  return writeLines(core, tried, core.o.layout.value, end(from), end(oldTo), lines);
}

/** Writes `lines` (two or more) at the page caret or over the page selection; call it once what was typed is written (`exclusive`).
 * The text of a file that was changed or busy is kept (`TypingCore.hold`); `nowhere` keeps the one
 * whose caret is gone (true: kept). */
export async function writePaste(core: TypingCore, lines: PasteLine[], nowhere?: () => boolean): Promise<void> {
  const { o, ed } = core;
  const l = o.layout.value;
  if (!l) return;
  const r = o.range();
  const ends = r?.map((c) => caretToOffset(o.textOf(c.page), c, o.fragmentsOf(c.page)));
  type End = { paragraph: number; offset: number };
  let from: End;
  let to: End;
  if (r && ends) {
    if (!ends[0] || !ends[1]) {
      logWordRefusal({ reason: "caret", detail: `range-${!ends[0] ? "start" : "end"}-unmapped` });
      return ed.notify("word_type_range_refused", true);
    }
    [from, to] = ends as [End, End];
  } else {
    const pos = o.caretPosition();
    if (!pos || pos.paragraph === null || pos.offset === null) {
      if (nowhere?.()) return;
      logWordRefusal({ reason: "caret", detail: "paste-no-caret" });
      return ed.notify("word_edit_refused_caret", true);
    }
    from = to = { paragraph: pos.paragraph, offset: pos.offset };
  }
  if (storyKey(l, from.paragraph) !== storyKey(l, to.paragraph)) return ed.notify("word_type_join_edge", true);
  const fromText = core.layoutText(from.paragraph) ?? "";
  const toText = core.layoutText(to.paragraph) ?? "";
  // The file's rules for typing in each paragraph the paste touches.
  const touched: [number, string, number, number][] = [[from.paragraph, fromText, from.offset, to.paragraph === from.paragraph ? to.offset : cpLength(fromText)]];
  if (to.paragraph !== from.paragraph) touched.push([to.paragraph, toText, 0, to.offset]);
  const sent = core.sent();
  const one = from.paragraph === to.paragraph;
  const pasted = lines.map(textOf).join("\n");
  /** Not written: the paragraph as it would read; over several paragraphs, only what was pasted. */
  const keep = (w: Refusal) => {
    if (w.reason === "refused") return;
    const text = one ? cpSlice(fromText, 0, from.offset) + pasted + cpSlice(toText, to.offset) : pasted;
    core.hold({ paragraph: from.paragraph, saved: one ? fromText : "", text, caret: (one ? from.offset : 0) + cpLength(pasted), range: null, links: [], breaks: [], owned: ed.aims.current(), aim: ed.aims.who(), ...(one ? {} : { joined: { failed: true, a: "", b: "", dir: 1 } }) }, w);
  };
  for (const [p, text, a, b] of touched) {
    const answer = await ed.check(p, text);
    if (!answer.ok) {
      ed.showError(answer.error);
      const { kind } = answer.error;
      return kind === "conflict" || kind === "busy" ? keep({ reason: kind, ...sent }) : undefined;
    }
    if (touchesField(utf16ToCp(text, answer.fields ?? []), a, b)) return ed.notify("word_edit_refused_field", true);
  }
  // Someone else's pages came during the checks: the place is one of the pages before.
  const now = o.layout.value;
  if (now !== l && !(now && (ed.onlyOwn(l, now) || samePlace(l, now, [from.paragraph, to.paragraph])))) return keep({ reason: "conflict", ...sent });
  if (!(await writeLines(core, core.tried, l, { ...from, text: fromText }, { ...to, text: toText }, lines))) keep(core.why());
}

export interface TypingPasteOptions {
  core: TypingCore;
  held: Pick<TypingHeld, "held" | "also" | "loose">;
  untaken: Set<TypedKey>;
  /** Where what is pasted now goes (`TypedKey.at`). */
  spot: (aim?: Aim) => KeySpot;
  leaving: () => unknown;
  writable: () => boolean;
  insert: (raw: string, own?: boolean, from?: Aim) => void;
  edit: (s: Session, a: number, b: number, insert: string) => boolean;
  /** Whether what is pasted now has a place (`useWordTyping`). */
  aimed: () => boolean;
  exclusive: (job: () => Promise<unknown>, from?: Aim) => Promise<unknown>;
  /** How many texts were kept so far because their write was refused. */
  givenUp: () => number;
}

export function typingPaste(c: TypingPasteOptions) {
  const { ed, session } = c.core;
  const { held, untaken } = c;

  /** ⌘V: one line is typed at the caret, or where it was asked for (`from`); two or more are written as one edit. */
  return function paste(pasted: string, html = "", from?: Aim) {
    if (!c.writable()) return;
    // What is kept of it (`untaken`, `also`) may be written later, too.
    // A copy of ours is plain text: with HTML it is another program's, and its numbers stay.
    const mark = html ? null : (c.core.o.port.setting?.load("copiedList") ?? null);
    const raw = writableText(withoutNumbers(pasted, mark));
    const own = ownCopy(pasted, mark);
    const lines = own ? plainLines(raw, true) : pasteLines(raw, html);
    const text = pasteText(raw, own).text;
    if (lines.length < 2) return c.insert(text, true, from);
    if (session.value?.owned && session.value.held) return c.insert(text, false, from);
    if (lines.length > MAX_PASTE_LINES || raw.length > MAX_PASTE_CHARS) return ed.notify("word_type_paste_big", true);
    const key = { text: raw, at: c.spot(from) };
    untaken.add(key);
    const kept = c.givenUp();
    const aim = from ?? ed.aims.now();
    const aimed = c.aimed();
    let ran = false;
    /** Its place is gone, or no pages came: into the bar, as typed letters are. */
    const nowhere = (reason: HeldReason) => {
      const s = aimed ? held.loose(reason) : null;
      return !!s && c.edit(s, 0, 0, text);
    };
    const last = () => ed.undoStack.value[ed.undoStack.value.length - 1];
    void c.exclusive(async () => {
      ran = true;
      const before = last();
      await writePaste(c.core, lines, () => nowhere("conflict"));
      if (last() && last() !== before) untaken.delete(key);
      else c.core.halt();
    }, aim).then(() => {
      // Pasted behind a text that was then refused: kept with it.
      const mine = kept !== c.givenUp() && !!held.held();
      if (mine && !ran) held.also(key);
      // Not one the user has discarded with the text before it.
      else if (!ran && untaken.has(key)) ed.aims.as(aim, () => nowhere("failed"));
      if (mine || !c.leaving()) untaken.delete(key);
    });
  };
}
