/**
 * Hyperlinks of a cell (the cell menu's Link, ⌘K): what the owner typed becomes a web address
 * (`url`) or a place in the workbook (`location`, `Sheet2!A1`), and a stored location is read
 * back into the sheet and cell to jump to.
 */

const WEB = /^(https?:\/\/|mailto:)/i;
/** `Sheet2!A1`, `'My sheet'!$B$3`, `Sheet2!A1:C9` (the jump goes to its first cell). */
const PLACE = /^(?:'((?:[^']|'')+)'|([^!'\s][^!']*))!\$?([A-Za-z]{1,3})\$?(\d{1,7})(?::\$?[A-Za-z]{1,3}\$?\d{1,7})?$/;
/** A bare cell on the current sheet: `B7`. */
const CELL = /^\$?([A-Za-z]{1,3})\$?(\d{1,7})$/;
/** A host name with a dot and no spaces: `example.com/docs`. */
const HOSTLIKE = /^[^\s/@]+\.[^\s/@]{2,}([/?#]\S*)?$/;

export interface LinkInput {
  url?: string;
  location?: string;
}

/** Column letters to a 0-based index (`A` → 0, `AA` → 26). */
export function lettersToCol(letters: string): number {
  let n = 0;
  for (const ch of letters.toUpperCase()) n = n * 26 + (ch.charCodeAt(0) - 64);
  return n - 1;
}

const quoted = (sheet: string) => (/^[A-Za-z_][A-Za-z0-9_.]*$/.test(sheet) ? sheet : `'${sheet.replace(/'/g, "''")}'`);

/**
 * What the Link box holds, read as a link: a web or mail address as typed, `example.com` with
 * `https://` in front, `Sheet2!A1` as a place, a bare `B7` as a place on `currentSheet`.
 * Null when it is none of these.
 */
export function linkFromInput(raw: string, currentSheet: string): LinkInput | null {
  const t = raw.trim();
  if (!t) return null;
  if (WEB.test(t)) return { url: t };
  if (PLACE.test(t)) return { location: t };
  const bare = CELL.exec(t);
  if (bare) return { location: `${quoted(currentSheet)}!${bare[1].toUpperCase()}${bare[2]}` };
  if (HOSTLIKE.test(t)) return { url: `https://${t}` };
  return null;
}

/** The address as the Link box shows it. */
export function inputFromLink(l: { url?: string | null; location?: string | null }): string {
  return l.url ?? l.location ?? "";
}

/** The sheet (null: the current one) and 0-based cell of a stored location. */
export function parseLocation(location: string): { sheet: string | null; row: number; col: number } | null {
  const t = location.trim();
  const m = PLACE.exec(t);
  if (m) return { sheet: (m[1] ? m[1].replace(/''/g, "'") : m[2]).trim(), row: Number(m[4]) - 1, col: lettersToCol(m[3]) };
  const c = CELL.exec(t);
  return c ? { sheet: null, row: Number(c[2]) - 1, col: lettersToCol(c[1]) } : null;
}
