/**
 * Text typed on a slide that could not be saved (the file changed, or it was being written): what
 * is kept of it, and what the file has now at the place it was typed in. Pure helpers of
 * `useSlideTyping`, which keeps the box open with the text until the user saves or discards it.
 */
import type { PptxSlideLayout, SlidePtRect, NewTextSpec, SlideTextError, SlideTextRefusal } from "./types";
import type { SlideTextKey } from "./slideMessages";
import type { SlideParagraph } from "./slideText";
import type { TypingSession } from "./useSlideTyping";
import { refusalKey, sameBody } from "./slideTyping";

/** Why the text was not saved; a refusal is about the text itself or its paragraph. */
export type HeldReason = "conflict" | "busy" | "failed" | SlideTextRefusal;

/** Why a write that wrote nothing keeps its text; `late`: the file had changed before it. */
export function reasonOf(e: SlideTextError | null, late = false): HeldReason {
  if (late || e?.kind === "conflict") return "conflict";
  if (e?.kind === "refused") return e.reason === "notFound" ? "conflict" : e.reason;
  return e?.kind === "busy" ? "busy" : "failed";
}

export function reasonKey(r: HeldReason): SlideTextKey {
  if (r === "conflict") return "slides_held_conflict";
  if (r === "busy") return "slides_held_busy";
  return r === "failed" ? "slides_held_failed" : refusalKey(r);
}

/** A text and its place: 0-based slide, the shape (0: not made yet), the cell, the paragraph. */
export interface HeldText {
  slide: number;
  shape: number;
  cell: [number, number] | null;
  para: number;
  /** What the user typed; "\n" separates paragraphs. */
  text: string;
  /** What the file had there when the typing began; null when that is not known. */
  base: string | null;
  /** The shape is made by the first text. */
  pending?: NewTextSpec;
  box: SlidePtRect;
  lineH: number;
  /** The slide or the shape is not in the file any more. */
  gone?: boolean;
  /** The part that is open in the box, with its selection in code points. */
  open?: { from: number; to: number };
  /** Why this one was not saved, when that is not the same for all. */
  reason?: HeldReason;
  /** It was not put into a text before it. */
  alone?: boolean;
}

/** One write of typed text. */
export interface TypingJob {
  slide: number;
  shape: number;
  cell: [number, number] | null;
  para: number;
  text: string;
  /** Merges the next paragraph into `para` (the text is not written). */
  join?: boolean;
  /** The write creates the shape first (`shape` is 0); `user` is the session that wanted it. */
  create?: NewTextSpec;
  owner?: TypingSession;
  /** What the file had in the paragraph, and where it is drawn: kept when the write fails. */
  base: string | null;
  box: SlidePtRect;
  lineH: number;
  /** `changes` when the text was typed, and what became of its slide since. */
  seen: number;
  gone?: boolean;
  /** Which of all edits it is (`useSlideEdits.asked`). */
  turn?: number;
  /** Why it was not written, once that is known of this one. */
  reason?: HeldReason;
}

/** A text on its way to the file when the writes stopped; `join`: only two paragraphs joined. */
export type UnsavedText = HeldText & { join?: boolean };

const cpLen = (s: string) => Array.from(s).length;

/**
 * The texts to keep of writes that did not happen, in their order, the open box last: text typed
 * later in the same paragraphs is put into the text before it (Enter splits a paragraph, the next
 * write then is about the new one).
 */
export function gather(writes: UnsavedText[]): HeldText[] {
  const out: HeldText[] = [];
  let joined = false;
  for (const { join, ...w } of writes) {
    if (join) {
      joined = true;
      continue;
    }
    const into = [...out].reverse().find((h) => h.slide === w.slide && h.shape === w.shape && !w.pending && String(h.cell) === String(w.cell) && w.para >= h.para && w.para <= h.para + h.text.split("\n").length - 1);
    if (!into) {
      // Paragraphs that were to be joined are still two in the file.
      out.push({ ...w, base: joined ? null : w.base, alone: true });
      continue;
    }
    const parts = into.text.split("\n");
    const k = w.para - into.para;
    const before = parts.slice(0, k).reduce((n, p) => n + cpLen(p) + 1, 0);
    parts[k] = w.text;
    into.text = parts.join("\n");
    into.gone ||= w.gone;
    into.alone = false;
    if (w.open) into.open = { from: before + w.open.from, to: before + w.open.to };
  }
  return out;
}

/** What names a slide from one version of the deck to the next. */
export const slideKeys = (l: PptxSlideLayout) => l.slides.map((s) => s.digest ?? s.title);

/** Where slide `i` of the deck `was` is in the deck `now`; null when it is gone or cannot be told. */
export function followSlide(was: string[], now: string[], i: number): number | null {
  if (was.length === now.length && was[i] === now[i]) return i;
  const at = now.flatMap((k, j) => (k === was[i] ? [j] : []));
  if (at.length === 1 && was.filter((k) => k === was[i]).length === 1) return at[0];
  // The slide itself changed, or it has twins: the slides around it tell.
  const n = Math.min(was.length, now.length);
  let head = 0;
  while (head < n && was[head] === now[head]) head++;
  let tail = 0;
  while (tail < n - head && was[was.length - 1 - tail] === now[now.length - 1 - tail]) tail++;
  if (i < head) return i;
  if (i >= was.length - tail) return i + now.length - was.length;
  return was.length === now.length && !was.includes(now[i]) ? i : null;
}

/**
 * The place of a kept text in the shown deck: `same` as when the typing began, `changed` by
 * someone else (`text`: what it says now), `gone`, or `done` when the file has the text already.
 */
export type HeldPlace = { state: "same" | "changed" | "done"; text: string } | { state: "gone" };

/** The kept text the user is asked about (`SlideHeldBar`); `more`: how many wait behind it. */
export interface HeldView {
  slide: number;
  text: string;
  reason: HeldReason;
  /** Null while the deck is not read. */
  place: HeldPlace | null;
  more: number;
  /** A write is on its way. */
  busy: boolean;
}

export function placeOf(h: HeldText, l: PptxSlideLayout, paragraphs: SlideParagraph[]): HeldPlace {
  const slide = l.slides[h.slide];
  if (h.gone || !slide) return { state: "gone" };
  if (h.pending) {
    const spec = h.pending;
    // Someone else has filled the placeholder.
    const free = spec.kind === "textBox" || !!slide.placeholders?.some((p) => p.shape === null && p.idx === spec.idx);
    return free ? { state: "same", text: "" } : { state: "gone" };
  }
  const body = paragraphs.filter((p) => p.slide === h.slide && sameBody(p, h.shape, h.cell));
  const id = String(h.shape);
  if (!body.length && !slide.placeholders?.some((p) => p.shape === id) && !slide.shapes.some((s) => s.id === id)) return { state: "gone" };
  // A paragraph without text has no lines in the layout.
  const text = body.find((p) => p.shapePara === h.para)?.chars.join("") ?? "";
  return { state: text === h.base ? "same" : text === h.text ? "done" : "changed", text };
}
