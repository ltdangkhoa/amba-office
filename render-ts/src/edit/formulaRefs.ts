/**
 * References in a formula being edited, as Excel shows them: every A1 reference
 * (`B2`, `$A$1:C3`, `A:B`, `2:5`, `'Sổ cái'!A1`) found in the draft with its place in the text
 * and its colour, the places where a clicked cell may be inserted, F4's `$` cycle, and the
 * text of a reference to insert. String literals are skipped; a function name such as
 * `LOG10(` is no reference.
 */
import type { CellRect } from "../grid/geometry.js";
import { colLetters } from "../grid/sheetLayout.js";

/** Excel's reference colours, cycled in order of first appearance. */
export const REF_COLORS = ["#2f6fdf", "#1a9b3c", "#9b33cc", "#c0392b", "#0097a7", "#d9730d", "#c2187a"] as const;

export interface FormulaRef {
  /** Offsets in the draft (`end` exclusive), sheet prefix included. */
  start: number;
  end: number;
  text: string;
  /** The sheet named in the reference, null for the edited cell's sheet. */
  sheet: string | null;
  rect: CellRect;
  /** Index into `REF_COLORS`; equal references share it. */
  color: number;
}

const MAX_ROW = 1_048_576;
const MAX_COL = 16_384;

/** `$AB` → 27 (1-based), null when not a column. */
function colOf(s: string): number | null {
  const m = /^\$?([A-Za-z]{1,3})$/.exec(s);
  if (!m) return null;
  let n = 0;
  for (const ch of m[1].toUpperCase()) n = n * 26 + ch.charCodeAt(0) - 64;
  return n >= 1 && n <= MAX_COL ? n : null;
}
function rowOf(s: string): number | null {
  const m = /^\$?(\d{1,7})$/.exec(s);
  if (!m) return null;
  const n = parseInt(m[1], 10);
  return n >= 1 && n <= MAX_ROW ? n : null;
}

/** One side of a reference: a cell, a whole column or a whole row (0-based). */
function partOf(s: string): { row: number | null; col: number | null } | null {
  const m = /^(\$?[A-Za-z]{1,3})?(\$?\d{1,7})?$/.exec(s);
  if (!m || (!m[1] && !m[2])) return null;
  const col = m[1] ? colOf(m[1]) : null;
  const row = m[2] ? rowOf(m[2]) : null;
  if ((m[1] && col === null) || (m[2] && row === null)) return null;
  return { row: row === null ? null : row - 1, col: col === null ? null : col - 1 };
}

/** The rectangle of an A1 reference without its sheet, null when it is none. */
export function rectOf(a1: string): CellRect | null {
  const [a, b, extra] = a1.split(":");
  if (extra !== undefined) return null;
  const p = partOf(a);
  const q = b === undefined ? p : partOf(b);
  if (!p || !q) return null;
  // A single part must be a cell; `A:B` needs columns on both sides, `1:2` rows.
  if (b === undefined && (p.row === null || p.col === null)) return null;
  if ((p.row === null) !== (q.row === null) || (p.col === null) !== (q.col === null)) return null;
  const r0 = p.row ?? 0;
  const r1 = q.row ?? MAX_ROW - 1;
  const c0 = p.col ?? 0;
  const c1 = q.col ?? MAX_COL - 1;
  return { firstRow: Math.min(r0, r1), lastRow: Math.max(r0, r1), firstCol: Math.min(c0, c1), lastCol: Math.max(c0, c1) };
}

const IDENT = /[A-Za-z0-9_.À-ỹ]/;
const REF_BODY = /^(\$?[A-Za-z]{1,3}\$?\d{1,7}(?::\$?[A-Za-z]{1,3}\$?\d{1,7})?|\$?[A-Za-z]{1,3}:\$?[A-Za-z]{1,3}|\$?\d{1,7}:\$?\d{1,7})/;

/** All references in a formula draft (`=…`), left to right. */
export function findRefs(draft: string): FormulaRef[] {
  if (!draft.startsWith("=")) return [];
  const out: FormulaRef[] = [];
  const colors = new Map<string, number>();
  let i = 1;
  while (i < draft.length) {
    const ch = draft[i];
    if (ch === '"') {
      // A string literal ("" is a quote inside it).
      i++;
      while (i < draft.length && !(draft[i] === '"' && draft[i + 1] !== '"')) i += draft[i] === '"' ? 2 : 1;
      i++;
      continue;
    }
    const prev = i > 0 ? draft[i - 1] : "";
    if (IDENT.test(prev) && ch !== "'") {
      i++;
      continue;
    }
    let sheet: string | null = null;
    let j = i;
    if (ch === "'") {
      // 'Sheet name'! ('' is a quote inside the name).
      let k = i + 1;
      let name = "";
      while (k < draft.length) {
        if (draft[k] === "'" && draft[k + 1] === "'") {
          name += "'";
          k += 2;
        } else if (draft[k] === "'") break;
        else name += draft[k++];
      }
      if (draft[k] === "'" && draft[k + 1] === "!") {
        sheet = name;
        j = k + 2;
      } else {
        i = k + 1;
        continue;
      }
    } else {
      const m = /^([A-Za-z_À-ỹ][A-Za-z0-9_.À-ỹ]*)!/.exec(draft.slice(i));
      if (m) {
        sheet = m[1];
        j = i + m[0].length;
      }
    }
    const body = REF_BODY.exec(draft.slice(j));
    const after = body ? draft[j + body[0].length] ?? "" : "";
    const rect = body ? rectOf(body[0]) : null;
    if (body && rect && !IDENT.test(after) && after !== "(" && after !== "!") {
      const end = j + body[0].length;
      const text = draft.slice(i, end);
      const key = `${(sheet ?? "").toLowerCase()}!${body[0].replace(/\$/g, "").toUpperCase()}`;
      if (!colors.has(key)) colors.set(key, colors.size % REF_COLORS.length);
      out.push({ start: i, end, text, sheet, rect, color: colors.get(key)! });
      i = end;
      continue;
    }
    i = j > i ? j : i + 1;
  }
  return out;
}

/** Characters after which a reference may be typed or pointed at. */
const OPENERS = new Set(["=", "(", ",", ";", "+", "-", "*", "/", "^", "&", "<", ">", ":", "%"]);

/**
 * Whether a reference may be inserted at `caret` of a formula draft: right after `=`, `(`, a
 * separator or an operator (spaces between allowed), outside a string literal.
 */
export function canInsertRef(draft: string, caret: number): boolean {
  if (!draft.startsWith("=") || caret < 1) return false;
  let quotes = 0;
  for (let i = 0; i < caret; i++) if (draft[i] === '"') quotes++;
  if (quotes % 2) return false;
  let i = caret - 1;
  while (i > 0 && draft[i] === " ") i--;
  return OPENERS.has(draft[i]) && draft[i] !== "%";
}

/** A sheet name as a formula writes it: quoted unless it is a plain identifier. */
export function sheetPrefix(name: string): string {
  const plain = /^[A-Za-z_][A-Za-z0-9_.]*$/.test(name) && !/^[A-Za-z]{1,3}\d+$/.test(name);
  return plain ? `${name}!` : `'${name.replace(/'/g, "''")}'!`;
}

/** The text of the reference to `rect` (a single cell, or a range), on `sheet` when given. */
export function refText(rect: CellRect, sheet: string | null = null): string {
  const cell = (r: number, c: number) => `${colLetters(c + 1)}${r + 1}`;
  const a = cell(rect.firstRow, rect.firstCol);
  const body = rect.firstRow === rect.lastRow && rect.firstCol === rect.lastCol ? a : `${a}:${cell(rect.lastRow, rect.lastCol)}`;
  return sheet === null ? body : sheetPrefix(sheet) + body;
}

/** F4 on one cell part: A1 → $A$1 → A$1 → $A1 → A1. */
function cycleCell(part: string): string {
  const m = /^(\$?)([A-Za-z]{1,3})(\$?)(\d+)$/.exec(part);
  if (!m) return part;
  const [, dc, col, dr, row] = m;
  const state = (dc ? 2 : 0) + (dr ? 1 : 0); // 0: A1, 3: $A$1, 1: A$1, 2: $A1
  const next: Record<number, [string, string]> = { 0: ["$", "$"], 3: ["", "$"], 1: ["$", ""], 2: ["", ""] };
  const [c, r] = next[state];
  return `${c}${col}${r}${row}`;
}

/**
 * F4 at `caret`: cycles `$` on the reference the caret is in or right after. Returns the new
 * draft and the reference's new span (selected, as Excel does), or null without a reference.
 */
export function cycleAbsolute(draft: string, caret: number): { draft: string; start: number; end: number } | null {
  const ref = findRefs(draft).find((r) => caret >= r.start && caret <= r.end);
  if (!ref) return null;
  const bang = ref.text.lastIndexOf("!");
  const prefix = bang >= 0 ? ref.text.slice(0, bang + 1) : "";
  const body = ref.text.slice(prefix.length);
  const parts = body.split(":");
  // Both corners follow the first one's state, as in Excel.
  const first = cycleCell(parts[0]);
  const flags = /^(\$?)[A-Za-z]+(\$?)/.exec(first);
  const cycled = parts.map((p, k) => {
    if (k === 0 || !flags) return k === 0 ? first : p;
    const m = /^\$?([A-Za-z]{1,3})\$?(\d+)$/.exec(p);
    return m ? `${flags[1]}${m[1]}${flags[2]}${m[2]}` : p;
  });
  const text = prefix + cycled.join(":");
  return { draft: draft.slice(0, ref.start) + text + draft.slice(ref.end), start: ref.start, end: ref.start + text.length };
}

/** The draft cut into plain and coloured runs (for the editor's coloured text). */
export function colorRuns(draft: string, refs: FormulaRef[] = findRefs(draft)): Array<{ text: string; color: string | null }> {
  const runs: Array<{ text: string; color: string | null }> = [];
  let at = 0;
  for (const r of refs) {
    if (r.start > at) runs.push({ text: draft.slice(at, r.start), color: null });
    runs.push({ text: draft.slice(r.start, r.end), color: REF_COLORS[r.color] });
    at = r.end;
  }
  if (at < draft.length) runs.push({ text: draft.slice(at), color: null });
  return runs;
}

/**
 * Excel closes the parentheses a formula left open when it is committed:
 * `=SUM(A1,'Sổ cái'!B4` → `=SUM(A1,'Sổ cái'!B4)`. Parentheses inside string literals and
 * quoted sheet names do not count. A draft that is not a formula, is balanced, or closes
 * more than it opens is returned unchanged (the host then reports it as before).
 */
export function closeFormula(draft: string): string {
  if (!draft.startsWith("=")) return draft;
  let depth = 0;
  let quote: '"' | "'" | null = null;
  for (let i = 1; i < draft.length; i++) {
    const ch = draft[i];
    if (quote) {
      if (ch === quote) {
        if (draft[i + 1] === quote) i++;
        else quote = null;
      }
      continue;
    }
    if (ch === '"' || ch === "'") quote = ch;
    else if (ch === "(") depth++;
    else if (ch === ")" && --depth < 0) return draft;
  }
  // An unterminated string literal is left to the host's own error.
  if (quote === '"' || depth === 0) return draft;
  return draft.trimEnd() + ")".repeat(depth);
}
