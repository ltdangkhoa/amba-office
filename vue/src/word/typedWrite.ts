/**
 * Saving the texts typed at several places that are not in the file (`typingHeld`): all of them in one user
 * edit, or none. Each goes into its own paragraph, found in the pages shown now and unchanged since it was
 * typed; where one is not certain nothing is written, and they can only be copied.
 */
import type { DocxPageLayout, DocxParaTarget, DocxReplaceResult, DocxTypedPlace } from "./types";
import type { OwnChange } from "./ownTrail";
import { placed } from "./placedEdit";
import { addressOf } from "./storyTarget";
import type { TypedPlace } from "./typedKeys";
import { cpLength, cpSlice } from "./typingModel";
import { findPlace, placeIn, type Place } from "./typingPlace";
import type { Session, TypingCore } from "./typingSession";
import { changedSpan } from "./textChange";
import type { CaretPlace } from "./wordSteps";
import { paragraphTexts } from "./wordDoc";

/** Where the first key of a place went: its paragraph, what that said, and what the key replaced there. */
export interface TypedOrigin {
  place: Place;
  text: string;
  from: number;
  to: number;
}

export function originOf(l: DocxPageLayout, at: { paragraph: number; from?: number; to?: number }): TypedOrigin | undefined {
  const text = paragraphTexts(l).get(at.paragraph)?.text;
  const place = text !== undefined && at.from !== undefined ? placeIn(l, at.paragraph, text) : null;
  return place ? { place, text: text!, from: at.from!, to: at.to ?? at.from! } : undefined;
}

/** A paragraph of the pages shown and what it is to say. */
export interface NewText {
  paragraph: number;
  expected: string;
  text: string;
  caret: number;
}

/** What the paragraphs of `l` are to say: the kept text of `s` and the `places` typed behind it; null when one of
 * them is not certain. */
export function newTexts(l: DocxPageLayout | null, s: Session, places: TypedPlace[]): NewText[] | null {
  if (!l) return null;
  const out: NewText[] = [{ paragraph: s.paragraph, expected: s.saved, text: s.text, caret: s.caret }];
  for (const { origin, typed } of places) {
    const now = origin && typed !== undefined ? findPlace(l, origin.place, origin.text) : null;
    if (!origin || !now || now.text !== origin.text) return null;
    // A second text in a paragraph: where it stands beside the first is not certain.
    if (out.some((e) => e.paragraph === now.paragraph)) return null;
    const { from, to } = origin;
    out.push({ paragraph: now.paragraph, expected: now.text, text: cpSlice(now.text, 0, from) + typed! + cpSlice(now.text, to), caret: from + cpLength(typed!) });
  }
  const target = JSON.stringify(addressOf(l, s.paragraph).target);
  return out.every((e) => JSON.stringify(addressOf(l, e.paragraph).target) === target) ? out : null;
}

const breaks = (t: string) => t.split("\n").length - 1;

/** What the edit does to the paragraphs, the last one first: their numbers are those before it. */
function changesOf(texts: NewText[]): OwnChange[] | null {
  if (texts.some((e) => breaks(e.expected) && breaks(e.text) !== breaks(e.expected))) return null;
  return [...texts].sort((a, b) => b.paragraph - a.paragraph).map(({ paragraph, expected, text }): OwnChange => {
    if (breaks(expected) || !breaks(text)) return { kind: "text", paragraph, text, was: expected };
    const lines = text.split("\n");
    const d = changedSpan(expected, text, -1);
    return { kind: "lines", paragraph, last: paragraph, count: lines.length, first: lines[0], end: lines[lines.length - 1], head: d.from, tail: cpLength(expected) - d.oldTo, was: { first: expected, end: expected } };
  });
}

/** The caret after the text typed last; null when an old line break is in the way. */
function caretOf(texts: NewText[]): CaretPlace | null {
  const last = texts[texts.length - 1];
  if (texts.some((e) => breaks(e.expected))) return null;
  const before = texts.filter((e) => e.paragraph < last.paragraph).reduce((n, e) => n + breaks(e.text), 0);
  const lines = cpSlice(last.text, 0, last.caret).split("\n");
  return { paragraph: last.paragraph + before + lines.length - 1, offset: cpLength(lines[lines.length - 1]) };
}

/** Writes `texts` of `l` in one step: "saved" only when the file says that it wrote them, "not" when one does not
 * fit and nothing was written; null when the write failed. */
export async function writeTexts({ ed }: Pick<TypingCore, "ed">, tried: TypingCore["tried"], l: DocxPageLayout, texts: NewText[]): Promise<"saved" | "not" | null> {
  const target: DocxParaTarget | undefined = addressOf(l, texts[0].paragraph).target;
  const places: DocxTypedPlace[] = texts.map(({ paragraph, expected, text, caret }) => ({ paragraph: addressOf(l, paragraph).paragraph, expected, text, caret }));
  const write = () =>
    ed.writeOwner<DocxReplaceResult>(
      placed(texts.map((e) => e.paragraph), (host, base) => host.replaceText([], "", base, target, places)),
      (r) => (r.revisionId ? caretOf(texts) : null),
      false,
      false,
      undefined,
      (r) => (r.revisionId ? changesOf(texts) : []),
    );
  const res = await tried(write);
  if (!res) return null;
  if (!res.revisionId || res.refused) return "not";
  ed.push({ kind: "owner", again: write, revisionId: res.revisionId });
  return "saved";
}
