/**
 * Typing a formula: which function name is being typed (autocomplete) and which argument of
 * which function the caret is in (the argument hint). Pure functions over the draft and the
 * caret; the UI is `useFormulaHints`.
 */
import { parseArg, type FnEntry } from "./functionCatalog.js";

const WORD = /[A-Za-z0-9_.]/;
/** The same for a name of the workbook, which takes the letters of every language. */
const NAME_CHAR = /[\p{L}\p{M}\p{N}_.\\]/u;
/** A name may start after these (after `=`, an operator, `(`, a separator). */
const BEFORE_NAME = new Set(["=", "(", ",", ";", "+", "-", "*", "/", "^", "&", "<", ">"]);

/** The unfinished function name before the caret and the span a completion replaces. */
export interface Completion {
  prefix: string;
  start: number;
  end: number;
}

/** Whether `pos` is inside a string literal or a quoted sheet name of the formula. */
function quotedAt(draft: string, pos: number): boolean {
  let quote: string | null = null;
  for (let i = 0; i < pos; i++) {
    const c = draft[i];
    if (quote) {
      if (c === quote) quote = null;
    } else if (c === '"' || c === "'") quote = c;
  }
  return quote !== null;
}

export function completionAt(draft: string, caret: number): Completion | null {
  if (!draft.startsWith("=") || caret < 2 || caret > draft.length) return null;
  let start = caret;
  while (start > 1 && NAME_CHAR.test(draft[start - 1])) start--;
  const prefix = draft.slice(start, caret);
  if (!/^[\p{L}_\\][\p{L}\p{M}\p{N}_.\\]*$/u.test(prefix)) return null;
  let i = start - 1;
  while (i > 0 && draft[i] === " ") i--;
  if (!BEFORE_NAME.has(draft[i])) return null;
  if (quotedAt(draft, start)) return null;
  let end = caret;
  while (end < draft.length && NAME_CHAR.test(draft[end])) end++;
  return { prefix, start, end };
}

/** Functions whose name starts with `prefix`, then those that contain it; at most `limit`. */
export function matchFunctions(prefix: string, catalog: readonly FnEntry[], limit = 8): FnEntry[] {
  const p = prefix.toUpperCase();
  if (!p) return [];
  const rank = (f: FnEntry) => f.rank ?? Number.MAX_SAFE_INTEGER;
  const common = [...catalog].sort((a, b) => rank(a) - rank(b));
  const starts = common.filter((f) => f.name.startsWith(p));
  const has = common.filter((f) => !f.name.startsWith(p) && f.name.includes(p));
  return [...starts, ...has].slice(0, limit);
}

/** The draft after choosing `name`: its text, and where the caret goes (after the `(`). */
export function applyCompletion(draft: string, c: Completion, name: string): { draft: string; caret: number } {
  const open = draft[c.end] === "(";
  const text = draft.slice(0, c.start) + name + (open ? "" : "(") + draft.slice(c.end);
  return { draft: text, caret: c.start + name.length + 1 };
}

/** The function the caret is inside, and the 0-based argument it is in. */
export interface ArgContext {
  name: string;
  index: number;
}

export function argContext(draft: string, caret: number): ArgContext | null {
  if (!draft.startsWith("=")) return null;
  const stack: Array<{ name: string; index: number }> = [];
  let braces = 0;
  const end = Math.min(caret, draft.length);
  for (let i = 1; i < end; i++) {
    const c = draft[i];
    if (c === '"' || c === "'") {
      // A string literal or a quoted sheet name; a doubled quote inside stays in it.
      i++;
      while (i < end) {
        if (draft[i] === c) {
          if (draft[i + 1] === c) i++;
          else break;
        }
        i++;
      }
      continue;
    }
    if (c === "{") braces++;
    else if (c === "}") braces = Math.max(0, braces - 1);
    else if (braces) continue;
    else if (c === "(") {
      let s = i;
      while (s > 1 && WORD.test(draft[s - 1])) s--;
      const name = draft.slice(s, i);
      stack.push({ name: /^[A-Za-z][A-Za-z0-9_.]*$/.test(name) ? name.toUpperCase() : "", index: 0 });
    } else if (c === ")") stack.pop();
    else if ((c === "," || c === ";") && stack.length) stack[stack.length - 1].index++;
  }
  for (let k = stack.length - 1; k >= 0; k--) if (stack[k].name) return stack[k];
  return null;
}

/** One piece of a signature; `current` marks the argument the caret is in. */
export interface SigPart {
  text: string;
  current: boolean;
}

/** The argument shown as current: past the end, the trailing repeating arguments cycle. */
export function currentArg(f: FnEntry, index: number): number {
  const n = f.args.length;
  if (index < n) return index;
  let first = n;
  while (first > 0 && parseArg(f.args[first - 1]).repeat) first--;
  if (first === n) return -1;
  const run = n - first;
  return first + ((index - first) % run);
}

/** `NAME(`, the arguments separated by `, ` (optional ones in `[ ]`, repeating ones with `…`), `)`. */
export function signatureParts(f: FnEntry, index: number): SigPart[] {
  const cur = currentArg(f, index);
  const parts: SigPart[] = [{ text: `${f.name}(`, current: false }];
  f.args.forEach((spec, i) => {
    const a = parseArg(spec);
    if (i) parts.push({ text: ", ", current: false });
    const label = a.name + (a.repeat ? ", …" : "");
    parts.push({ text: a.optional ? `[${label}]` : label, current: i === cur });
  });
  parts.push({ text: ")", current: false });
  return parts;
}

/** An Excel table the hint list completes: its name and column names (a layout `SheetTable` fits). */
export interface HintTable {
  name: string;
  columns?: readonly string[];
}

/** A row of the hint list: a function, or (with `kind`) a table name or a table's column. */
export interface HintEntry extends FnEntry {
  kind?: "table" | "column" | "name";
}

/** The unfinished column name after `Table[` (or `Table[@`) before the caret, and its span. */
export interface ColumnCompletion {
  table: string;
  prefix: string;
  start: number;
  end: number;
}

const TABLE_CHAR = /[\p{L}\p{N}_.\\]/u;

/** The column being typed inside `Table[…` at the caret (no `]` yet); null elsewhere. */
export function columnCompletionAt(draft: string, caret: number): ColumnCompletion | null {
  if (!draft.startsWith("=") || caret < 3 || caret > draft.length) return null;
  let i = caret;
  while (i > 1 && !"[]\"(),;".includes(draft[i - 1])) i--;
  if (draft[i - 1] !== "[") return null;
  const open = i - 1;
  let j = open;
  while (j > 1 && TABLE_CHAR.test(draft[j - 1])) j--;
  const table = draft.slice(j, open);
  if (!table || !/^[\p{L}_\\]/u.test(table)) return null;
  let k = j - 1;
  while (k > 0 && draft[k] === " ") k--;
  if (!BEFORE_NAME.has(draft[k]) || quotedAt(draft, j)) return null;
  const start = draft[i] === "@" && caret > i ? i + 1 : i;
  let end = caret;
  while (end < draft.length && !"[]\"(),;+-*/^&<>=".includes(draft[end])) end++;
  return { table, prefix: draft.slice(start, caret), start, end };
}

const nameEntry = (name: string): HintEntry => ({ name, args: [], en: "Name", vi: "Tên", kind: "name" });
const tableEntry = (name: string): HintEntry => ({ name, args: [], en: "Table", vi: "Bảng", kind: "table" });

/** Tables whose name starts with `prefix`, then those that contain it (case-insensitive). */
export function matchTables(prefix: string, tables: readonly HintTable[], limit = 8): HintEntry[] {
  const p = prefix.toUpperCase();
  if (!p) return [];
  const up = (t: HintTable) => t.name.toUpperCase();
  const starts = tables.filter((t) => up(t).startsWith(p));
  const has = tables.filter((t) => !up(t).startsWith(p) && up(t).includes(p));
  return [...starts, ...has].slice(0, limit).map((t) => tableEntry(t.name));
}

/** Columns of `table` whose name starts with `prefix`, then those that contain it; every
 * column for an empty prefix. */
export function matchTableColumns(prefix: string, table: HintTable, limit = 8): HintEntry[] {
  const p = prefix.toUpperCase();
  const cols = table.columns ?? [];
  const starts = cols.filter((c) => c.toUpperCase().startsWith(p));
  const has = p ? cols.filter((c) => !c.toUpperCase().startsWith(p) && c.toUpperCase().includes(p)) : [];
  return [...starts, ...has].slice(0, limit).map((c) => ({ name: c, args: [], en: `Column of ${table.name}`, vi: `Cột của ${table.name}`, kind: "column" as const }));
}

/** Functions, tables and defined names (`names`) for a name being typed: a defined name typed whole first, then what
 * starts with the text (functions, then the workbook's own, which always keep their place), then what contains it; at
 * most `limit`. */
export function matchNames(prefix: string, catalog: readonly FnEntry[], tables: readonly HintTable[], limit = 8, names: readonly string[] = []): HintEntry[] {
  const p = prefix.toUpperCase();
  const fns = matchFunctions(prefix, catalog, catalog.length);
  const named = p ? names.filter((n) => n.toUpperCase().includes(p)).map(nameEntry) : [];
  const whole = named.filter((e) => e.name.toUpperCase() === p);
  if (whole.length) return [...whole, ...matchNames(prefix, catalog, tables, limit - 1, names.filter((n) => n.toUpperCase() !== p))].slice(0, limit);
  const tbl = [...named, ...matchTables(prefix, tables, limit)];
  const first = (e: FnEntry) => e.name.toUpperCase().startsWith(p);
  const tblStarts = tbl.filter(first).slice(0, limit);
  const starts = [...fns.filter(first).slice(0, Math.max(0, limit - tblStarts.length)), ...tblStarts];
  return [...starts, ...fns.filter((e) => !first(e)), ...tbl.filter((e) => !first(e))].slice(0, limit);
}

/** The draft after choosing the defined name `name`, the caret after it. */
export function applyNameCompletion(draft: string, c: Completion, name: string): { draft: string; caret: number } {
  return { draft: draft.slice(0, c.start) + name + draft.slice(c.end), caret: c.start + name.length };
}

/** The draft after choosing table `name` for a name completion: `Name[`, the caret after `[`. */
export function applyTableCompletion(draft: string, c: Completion, name: string): { draft: string; caret: number } {
  const open = draft[c.end] === "[";
  const text = draft.slice(0, c.start) + name + (open ? "" : "[") + draft.slice(c.end);
  return { draft: text, caret: c.start + name.length + 1 };
}

/** A column name as a structured reference writes it: `[`, `]`, `#` and `'` escaped with `'`. */
export function escapeColumn(name: string): string {
  return name.replace(/([[\]#'])/g, "'$1");
}

/** The draft after choosing column `name`: `Name]`, the caret after the `]`. */
export function applyColumnCompletion(draft: string, c: ColumnCompletion, name: string): { draft: string; caret: number } {
  const col = escapeColumn(name);
  const close = draft[c.end] === "]";
  const text = draft.slice(0, c.start) + col + "]" + draft.slice(close ? c.end + 1 : c.end);
  return { draft: text, caret: c.start + col.length + 1 };
}
