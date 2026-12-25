/**
 * A format that goes with an Enter: the letters typed under it are in the file or on their way there without it,
 * the split comes behind it. Until the file has the split, the letters are drawn with the format, and so is what
 * is typed in the new paragraph where it will be like them.
 */
import type { DocxFormatChange } from "./types";
import type { ParaAddress } from "./storyTarget";
import { cpLength } from "./typingModel";
import type { Session, SplitMark } from "./typingSession";
import type { TypedFormat } from "./typingOptions";
import { NEXT_PARAGRAPH, type WaitingFormat } from "./typedRows";
import { cameFrom } from "./typingSure";

/** A format taken from the format bar for the write chain. */
export interface TakenFormat extends TypedFormat {
  /** Writes it into `paragraph`, which says `text` in the file; null: refused (the reason is shown). */
  write: (paragraph: number, text: string, address?: ParaAddress) => Promise<unknown>;
}

/** What `SplitMark.format` keeps of it: letters `[at, end)` of the paragraph before the Enter. */
export interface EnterFormat {
  change: DocxFormatChange;
  at: number;
  end: number;
  /** The letters behind it that do not have it; none where what is typed behind the Enter does not get it. */
  rest?: number;
}

/** `w` for an Enter at `at` of `text`: what is typed behind it is like the letter after it, or in an empty
 * paragraph like the one before the Enter. */
export function enterFormat(w: TypedFormat, text: string, at: number): EnterFormat {
  const [end, all] = [w.at + w.len, cpLength(text)];
  return { change: w.change, at: w.at, end, ...(at < end || at === all ? { rest: all - end } : {}) };
}

/** Letters from `at` of text `text` on, to `end` counted from the start of that text on through those after it. */
export interface DrawnFormat {
  text: number;
  at: number;
  end: number;
  change: DocxFormatChange;
}

/** The format an Enter before `s` took along, for its paragraphs `texts`; null once the file has it, and where it is not
 * certain which letters it is for. */
export function drawnFormat(s: Session, texts: string[]): DrawnFormat | null {
  let made: SplitMark | undefined;
  for (let f: Session | undefined = s; f && !made; f = cameFrom(f)) if (f.made?.format && !f.made.done && !f.made.failed) made = f.made;
  if (!made?.format) return null;
  let text = 0;
  for (let m: SplitMark | undefined = made; m?.head; m = m.prev) text++;
  const { change, at, end, rest } = made.format;
  // Only the parts from there on, which an Enter taken back made one again.
  if (!texts[text]?.startsWith(made.part)) return null;
  const all = texts.slice(text).reduce((n, t) => n + cpLength(t), 0);
  const to = rest === undefined ? Math.min(end, cpLength(made.part)) : all - rest;
  return to > at ? { text, at, end: to, change } : null;
}

/** The same in `text`, all paragraphs with `NEXT_PARAGRAPH` between them. */
export function spanOf(f: DrawnFormat | null, text: string): WaitingFormat | null {
  if (!f) return null;
  const texts = text.split(NEXT_PARAGRAPH);
  const start = texts.slice(0, f.text).reduce((n, t) => n + cpLength(t) + 1, 0);
  let [to, k] = [f.end, f.text];
  for (let left = f.end; k < texts.length - 1 && left > cpLength(texts[k]); k++) {
    left -= cpLength(texts[k]);
    to++;
  }
  return { from: start + f.at, to: start + to, change: f.change };
}
