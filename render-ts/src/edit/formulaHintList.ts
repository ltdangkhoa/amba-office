/**
 * Function autocomplete and the argument hint while a formula is typed, headless, for the cell
 * editor and the formula bar alike (one session, one draft; the field with the focus has the
 * caret). While the list is open, ↑/↓ move in it, Tab or Enter insert `NAME(`, Esc closes it
 * and keeps editing; a draft closed with Esc opens the list again once it changes. The host's
 * key handler asks `onKey` first.
 *
 * Framework-free: the state (caret, highlighted index, the Esc-closed draft, the popup anchor)
 * is plain data announced through `onChange`; what the popup shows is derived from it and the
 * draft by the pure functions below (`hintMatches`, `hintListOpen`, `hintItems`,
 * `argumentHint`), so a host can keep them as its own derived values. The host measures the
 * focused field (`measure`), places its caret after an insert (`placeCaret`), and tells the
 * model when the session opened or closed, the caret moved or the match list changed.
 */
import type { OfficeLocale } from "./numberLocale.js";
import { describeFunction, findFunction, FUNCTION_CATALOG, type FnEntry } from "./functionCatalog.js";
import {
  applyColumnCompletion,
  applyCompletion,
  applyNameCompletion,
  applyTableCompletion,
  argContext,
  columnCompletionAt,
  completionAt,
  matchFunctions,
  matchNames,
  matchTableColumns,
  signatureParts,
  type Completion,
  type HintEntry,
  type HintTable,
  type SigPart,
} from "./formulaHints.js";
import { isFormulaDraft, type FormulaSession } from "./formulaPoint.js";
import type { CellEditorKey } from "./cellEditor.js";

/** Where the popup goes: under the focused field (viewport pixels). */
export interface HintAnchor {
  left: number;
  top: number;
  width: number;
}

/** The hint list's state; a new object after every change. */
export interface FormulaHintState {
  /** The caret in the draft (the focused field's). */
  readonly caret: number;
  /** The highlighted function of the list. */
  readonly index: number;
  /** The draft whose list was closed with Esc; a change of the draft opens it again. */
  readonly dismissed: string | null;
  readonly anchor: HintAnchor | null;
}

/** The signature with the current argument marked, and the function's description. */
export interface ArgumentHint {
  parts: SigPart[];
  text: string;
}

/** The completion at the caret of a formula draft (null outside a formula or a name). */
export function hintCompletion(formula: boolean, draft: string, caret: number): Completion | null {
  return formula ? completionAt(draft, caret) : null;
}

/** The functions the list offers for a completion. */
export function hintMatches(completion: Completion | null, catalog: readonly FnEntry[] = FUNCTION_CATALOG): FnEntry[] {
  return completion ? matchFunctions(completion.prefix, catalog) : [];
}

/** The list is shown: there are matches (an exact, finished name still offers itself) and this draft was not closed with Esc. */
export function hintListOpen(matches: readonly FnEntry[], dismissed: string | null, draft: string): boolean {
  return matches.length > 0 && dismissed !== draft;
}

/** The list's rows: each function's name and its description in `locale`. */
export function hintItems(matches: readonly FnEntry[], locale: OfficeLocale): Array<{ name: string; text: string }> {
  return matches.map((f) => ({ name: f.name, text: describeFunction(f, locale) }));
}

/** The argument hint inside `NAME(` (none while the list is open or outside a formula). */
export function argumentHint(formula: boolean, open: boolean, draft: string, caret: number, locale: OfficeLocale): ArgumentHint | null {
  if (!formula || open) return null;
  const ctx = argContext(draft, caret);
  const f = ctx && findFunction(ctx.name);
  return ctx && f ? { parts: signatureParts(f, ctx.index), text: describeFunction(f, locale) } : null;
}

export interface FormulaHintListOptions {
  session: Pick<FormulaSession, "editing" | "draft" | "setDraft">;
  /** The focused field of the session: its caret (null: the draft's end) and where the popup goes. */
  measure: () => { caret: number | null; anchor: HintAnchor | null };
  /** After an insert: focus the session's field and put its caret at `caret`, then `syncCaret`. */
  placeCaret: (caret: number) => void;
  /** The functions offered (default: the whole catalogue). */
  catalog?: readonly FnEntry[];
  /**
   * The workbook's Excel tables (the layout's): their names are offered with the functions
   * (choosing one inserts `Name[`), and inside `Name[` its columns (choosing one inserts `Col]`).
   */
  tables?: () => readonly HintTable[] | null | undefined;
  /** The defined names a formula of the shown sheet can use, offered with the functions. */
  names?: () => readonly string[] | null | undefined;
}

export interface FormulaHintList {
  state(): FormulaHintState;
  /** Calls `fn` after every state change; returns the unsubscribe. */
  onChange(fn: (s: FormulaHintState) => void): () => void;
  /** Whether an open editor holds a formula. */
  formula(): boolean;
  /** The completion at the caret, the matches and whether the list is shown, from the current state. */
  completion(): Completion | null;
  /** Functions, and with `tables` table names or (inside `Name[`) columns (`HintEntry.kind`). */
  matches(): HintEntry[];
  open(): boolean;
  /** Reads the caret and the anchor from the focused field. */
  syncCaret(): void;
  /** A caret move that is not typing (arrows, Home/End, a click): synced while a session is open. */
  caretMoved(): void;
  /** The session opened or closed: the list starts over; closed, the popup has no anchor. */
  editingChanged(editing: boolean): void;
  /** The match list changed: the first one is highlighted. */
  matchesChanged(): void;
  /** Highlights row `i` (a hover). */
  setIndex(i: number): void;
  /** Inserts the function at `i` of the list (default: the highlighted one); the caret goes after its `(`. */
  accept(i?: number): boolean;
  /** A key in the cell editor or the formula bar; true when the list used it. */
  onKey(e: CellEditorKey): boolean;
}

export function createFormulaHintList(o: FormulaHintListOptions): FormulaHintList {
  const ed = o.session;
  const catalog = o.catalog ?? FUNCTION_CATALOG;
  let s: FormulaHintState = { caret: 0, index: 0, dismissed: null, anchor: null };
  const listeners = new Set<(s: FormulaHintState) => void>();
  function set(patch: Partial<FormulaHintState>) {
    s = { ...s, ...patch };
    for (const fn of [...listeners]) fn(s);
  }

  const formula = () => isFormulaDraft(!!ed.editing(), ed.draft());
  const completion = () => hintCompletion(formula(), ed.draft(), s.caret);
  const tables = () => o.tables?.() ?? [];
  const columnCompletion = () => (formula() ? columnCompletionAt(ed.draft(), s.caret) : null);
  const matches = (): HintEntry[] => {
    const cc = columnCompletion();
    if (cc) {
      const t = tables().find((x) => x.name.toUpperCase() === cc.table.toUpperCase());
      return t ? matchTableColumns(cc.prefix, t) : [];
    }
    const c = completion();
    if (!c || (!o.tables && !o.names)) return hintMatches(c, catalog);
    return matchNames(c.prefix, catalog, tables(), undefined, o.names?.() ?? []);
  };
  const open = () => hintListOpen(matches(), s.dismissed, ed.draft());

  function syncCaret() {
    const m = o.measure();
    set({ caret: m.caret ?? ed.draft().length, anchor: m.anchor });
  }

  function accept(i: number = s.index): boolean {
    const f = matches()[i];
    const cc = f?.kind === "column" ? columnCompletion() : null;
    const c = cc ? null : completion();
    if (!f || (!c && !cc)) return false;
    const out = cc ? applyColumnCompletion(ed.draft(), cc, f.name) : f.kind === "table" ? applyTableCompletion(ed.draft(), c!, f.name) : f.kind === "name" ? applyNameCompletion(ed.draft(), c!, f.name) : applyCompletion(ed.draft(), c!, f.name);
    ed.setDraft(out.draft);
    set({ caret: out.caret });
    o.placeCaret(out.caret);
    return true;
  }

  function onKey(e: CellEditorKey): boolean {
    if (!open() || e.isComposing || e.keyCode === 229 || e.metaKey || e.ctrlKey || e.altKey) return false;
    const n = matches().length;
    switch (e.key) {
      case "ArrowDown":
      case "ArrowUp":
        e.preventDefault();
        set({ index: (s.index + (e.key === "ArrowDown" ? 1 : n - 1)) % n });
        return true;
      case "Tab":
      case "Enter":
        if (e.shiftKey) return false;
        // A defined name that is there already has nothing to add: the key ends the formula.
        if (matches()[s.index]?.kind === "name" && matches()[s.index].name.toUpperCase() === completion()?.prefix.toUpperCase()) return false;
        e.preventDefault();
        return accept();
      case "Escape":
        e.preventDefault();
        set({ dismissed: ed.draft() });
        return true;
      default:
        return false;
    }
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    formula,
    completion,
    matches,
    open,
    syncCaret,
    caretMoved: () => {
      if (ed.editing()) syncCaret();
    },
    editingChanged(editing) {
      set(editing ? { dismissed: null, index: 0 } : { dismissed: null, index: 0, anchor: null });
    },
    matchesChanged: () => set({ index: 0 }),
    setIndex: (i) => set({ index: i }),
    accept,
    onKey,
  };
}
