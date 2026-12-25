/**
 * The lines of one text of a page (the document's, one header, note or box), as Rust sent them: a
 * selection stays in the text it began in. A page without such lines has no story to tell.
 */
import type { DocCaret } from "./caretNav";
import type { PageText } from "./pageText";

type TextOf = (page: number) => PageText | null;

const pieceOf = (pt: PageText | null, line: number) => pt?.lined?.page.pieces[pt.lines[line]?.laid?.piece ?? -1];

/** The text a line belongs to; null when nothing tells it. */
export const storyOf = (pt: PageText | null, line: number): string | null => pieceOf(pt, line)?.story ?? null;

/** Its first and last line on a page, a table's header row that is drawn again left out; null when it has none there. */
export function linesOfStory(pt: PageText | null, story: string): [first: number, last: number] | null {
  const own = pt?.lines.flatMap((_, i) => (pieceOf(pt, i)?.story === story && !pieceOf(pt, i)!.repeated ? [i] : []));
  return own?.length ? [own[0], own[own.length - 1]] : null;
}

/**
 * The last (`dir` 1) or first (−1) place of `story` on the way from `page` back to `home`, a page that has it.
 * A page on the way that is not read is asked for (`missing`) and nothing is told.
 */
export function endOfStory(textOf: TextOf, story: string, page: number, home: number, dir: 1 | -1, missing?: (page: number) => void): DocCaret | null {
  for (let p = page; dir > 0 ? p >= home : p <= home; p -= dir) {
    const pt = textOf(p);
    if (!pt?.lined) return missing?.(p), null;
    const line = linesOfStory(pt, story)?.[dir > 0 ? 1 : 0];
    if (line !== undefined) return { page: p, line, index: dir > 0 ? pt.lines[line].chars.length : 0 };
  }
  return null;
}
