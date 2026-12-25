/**
 * The question to the layout for the lines of a typed text (`WordReads.typedLines`): which paragraphs of the
 * file the text stands for, what they say there now, and the text in their place. While writes are on their
 * way the file is behind what is drawn: an Enter it does not have yet, a join, a removed selection. That is
 * told from the marks those keys left on the session.
 */
import type { WordTypedAsk } from "./port";
import type { DocxPageLayout } from "./types";
import { movedOffset } from "./ownTrail";
import { addressOf, isHeaderFooter, storyAt, type ParaAddress } from "./storyTarget";
import { cpLength, cpSlice } from "./typingModel";
import type { DrawnFormat } from "./typedFormat";
import type { TypedFormat } from "./typingOptions";
import type { Session, Shown } from "./typingSession";
import { sessionAddress } from "./typingSure";

/** Paragraphs of the file: the first one, how many, and what they say: all of them, or the first and the last. */
interface InFile {
  first: number;
  count: number;
  texts: string[];
  breaks: WordTypedAsk["breaks"];
  /** Where in the first text a removed selection began. */
  cut?: number;
}

/** What the file has of the paragraph of `s` and of the `above` ones Enters split off it; null: it never will have it. */
function inFile(s: Session, above: number): InFile | null {
  const j = s.joined;
  if (j && !j.done) {
    if (j.failed) return null;
    if (j.removed) return { first: s.paragraph, count: j.removed.count, texts: j.removed.ends, breaks: [], cut: composedAt(j.removed.ends[0], j.removed.from) };
    if (!j.from) return null;
    if (j.unsplit) return inFile(j.from, above + 1);
    const own = inFile(j.from, 0);
    if (!own || own.texts.length !== own.count) return null;
    const count = own.count + 1;
    // A paragraph that holds a break alone goes with it.
    const drop = (paragraph: number) => (j.drop ? [{ paragraph, offset: 0, drop: true }] : []);
    if (j.dir > 0) return { ...own, count, texts: [...own.texts, j.b], breaks: [...own.breaks, ...drop(j.drop === "own" ? 0 : own.count)] };
    return { first: own.first - 1, count, texts: [j.a, ...own.texts], breaks: [...own.breaks.map((b) => ({ ...b, paragraph: b.paragraph + 1 })), ...drop(j.drop === "own" ? own.count : 0)] };
  }
  const made = above > 0 ? s.made : undefined;
  if (made) {
    if (made.failed) return null;
    const from = inFile(made.from, above - 1);
    // Until the Enter is written the paragraph it was pressed in is whole.
    if (!from || !made.done) return from;
    return { ...from, count: from.count + 1, texts: [...from.texts.slice(0, -1), made.part, s.saved] };
  }
  return { first: s.paragraph, count: 1, texts: [s.saved], breaks: (s.going ?? []).map(({ at }) => ({ paragraph: 0, offset: movedOffset(s.text, s.saved, at) })) };
}

export interface TypedQuestion {
  ask: WordTypedAsk;
  target?: ParaAddress["target"];
}

/** Offset `at` of `text` in the composed text, which the layout counts. */
const composedAt = (text: string, at: number) => cpLength(cpSlice(text, 0, at).normalize("NFC"));

/** The question for the session `s`, drawn as `v`. `composition` stands at its caret; `entered`: the format an Enter took along. */
export function typedQuestion(l: DocxPageLayout, s: Session, v: Shown, composition: string, waiting: TypedFormat | null, page: number, entered: DrawnFormat | null = null): TypedQuestion | null {
  const has = inFile(s, v.texts.length - 1);
  if (!has) return null;
  const last = v.texts.length - 1;
  const text = withComposition(s.text, s.caret, composition);
  const at = (offset: number) => composedAt(text, offset);
  const { paragraph, target } = sessionAddress(s, has.first) ?? addressOf(l, has.first);
  const ask: WordTypedAsk = {
    first: paragraph,
    count: has.count,
    expected: has.texts,
    texts: [...v.texts.slice(0, last), text],
    caret: { text: last, offset: at(s.caret + cpLength(composition)) },
    breaks: has.breaks,
  };
  if (has.cut !== undefined) ask.cut = has.cut;
  if (waiting) ask.format = { range: { text: last, start: at(waiting.at), end: at(waiting.at + waiting.len) }, change: waiting.change };
  else if (entered) {
    const from = ask.texts.slice(entered.text).join("");
    ask.format = { range: { text: entered.text, start: composedAt(from, entered.at), end: composedAt(from, entered.end) }, change: entered.change };
  }
  if (composition) ask.composing = { text: last, start: at(s.caret), end: at(s.caret + cpLength(composition)) };
  if (isHeaderFooter(storyAt(l, v.paragraph))) ask.page = page;
  return { ask, target };
}

/** `text` with what is still composed at `caret`. */
export const withComposition = (text: string, caret: number, composition: string) => (composition ? cpSlice(text, 0, caret) + composition + cpSlice(text, caret) : text);

/** The question for paragraph `paragraph` of the pages shown as it is: it gets the layout ready for what is typed next. */
export function restingQuestion(l: DocxPageLayout, paragraph: number, text: string, offset: number, page: number): TypedQuestion {
  const { paragraph: first, target } = addressOf(l, paragraph);
  return { ask: { first, count: 1, expected: [text], texts: [text], caret: { text: 0, offset: composedAt(text, offset) }, breaks: [], ...(isHeaderFooter(storyAt(l, paragraph)) ? { page } : {}) }, target };
}
