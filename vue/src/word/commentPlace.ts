/** What an unsent Word comment or reply belongs to, as a key that finds it again in a later state of the file, or not at all. */
import type { DocxPageLayout, DocxRange } from "./types";
import { cpSlice, writableText } from "./typingModel";
import type { CommentThread } from "./commentCards";
import { paragraphTexts } from "./wordDoc";

/** The new comment that is being written: the paragraph it is on and the words. One object for one comment: `key` changes in it while
 * the user types in that paragraph. */
export interface CommentPlace {
  readonly id: number;
  key: string;
  words: string;
}

/** Most characters of the commented words that are shown. */
const SHOWN_WORDS = 60;

/** The numbers of the paragraphs that read `text`. */
const alike = (l: DocxPageLayout, text: string) => [...paragraphTexts(l).values()].filter((p) => p.text === text).map((p) => p.paragraph);

/** A cell of a table often reads like another one did before an edit: there the paragraphs beside it have to be the same too. */
function beside(l: DocxPageLayout, n: number): [string, string] | null {
  const texts = paragraphTexts(l);
  return texts.get(n)?.frags.some((f) => f.cell) ? [texts.get(n - 1)?.text ?? "", texts.get(n + 1)?.text ?? ""] : null;
}

/**
 * By its text while no other paragraph reads the same. One of several, an empty one, or one of a file that is not
 * read to its end is told by nothing but its number, and that says something in this version of the file only.
 */
export function commentKey(range: DocxRange, l: DocxPageLayout): string {
  const like = alike(l, range.fromText);
  const alone = !l.partial && !!range.fromText.trim() && like.length === 1 && like[0] === range.from;
  return JSON.stringify([range.fromText, alone ? null : [range.from, l.fileVersion], beside(l, range.from)]);
}

/** Whether the file still has the one paragraph that `key` names. */
export function commentStands(key: string, l: DocxPageLayout): boolean {
  try {
    const [text, at, sides] = JSON.parse(key) as [string, [number, string] | null, [string, string] | null];
    if (at) return at[1] === l.fileVersion;
    const like = alike(l, text);
    return like.length === 1 && JSON.stringify(beside(l, like[0])) === JSON.stringify(sides);
  } catch {
    return false;
  }
}

const sameText = (a: string, b: string) => writableText(a).trim() === writableText(b).trim();

/** How many comments of `author` that read `text` the paragraph has that `key` names. Null when that is not certain:
 * the paragraph is told by its number only, another one reads the same, or the file is not read to its end. */
export function commentsLike(key: string, text: string, author: string, threads: CommentThread[], l: DocxPageLayout): number | null {
  if (l.partial || !commentStands(key, l)) return null;
  const [para, at] = JSON.parse(key) as [string, unknown];
  const [number] = alike(l, para);
  return at ? null : threads.filter((th) => th.start?.[0] === number && th.root.author === author && sameText(th.root.text, text)).length;
}

/** How many replies of `author` that read `text` the comment has that `key` names; null as for `commentsLike`. */
export function repliesLike(key: string, text: string, author: string, threads: CommentThread[], keys: Map<string, string>, l: DocxPageLayout): number | null {
  const th = threads.find((x) => keys.get(x.root.id) === key);
  if (l.partial || !th || key === byNumber(JSON.parse(key)[0], th, l)) return null;
  return th.replies.filter((r) => r.author === author && sameText(r.text, text)).length;
}

/** The key of a comment that nothing but its number tells from another one. */
const byNumber = (placed: string, th: CommentThread, l: DocxPageLayout) => JSON.stringify([placed, th.root.id, l.fileVersion]);

/**
 * What each comment is known by, by its number, which says nothing by itself: another program numbers comments anew.
 * Those of one author, time and text are told apart by the paragraph they are on, and when that reads the same too, by
 * their number in this version of the file only.
 */
export function replyKeys(threads: CommentThread[], l: DocxPageLayout): Map<string, string> {
  const count = (list: string[]) => list.reduce((m, k) => m.set(k, (m.get(k) ?? 0) + 1), new Map<string, number>());
  const plain = threads.map(({ root }) => JSON.stringify([root.author, root.date, root.text]));
  const placed = threads.map((th, i) => JSON.stringify([plain[i], th.start ? (paragraphTexts(l).get(th.start[0])?.text ?? null) : null]));
  const [alike, together] = [count(plain), count(placed)];
  return new Map(threads.map((th, i) => [th.root.id, alike.get(plain[i]) === 1 ? plain[i] : together.get(placed[i]) === 1 ? placed[i] : byNumber(placed[i], th, l)]));
}

/** The commented words, or the paragraph's first ones when the comment is on a place between words. */
export function commentWords(r: DocxRange): string {
  const chosen = cpSlice(r.fromText, r.fromOffset, r.from === r.to ? r.toOffset : undefined);
  const words = Array.from((chosen.trim() || r.fromText).replace(/\s+/g, " ").trim());
  return words.length > SHOWN_WORDS ? `${words.slice(0, SHOWN_WORDS).join("")}…` : words.join("");
}
