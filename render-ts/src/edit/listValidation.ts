/**
 * List data validation of a grid, headless. The host reads the rule that covers a cell
 * (`transport.readValidationList`: an inline list, a range or a defined name, at most 1000
 * values); this model asks for the active cell's rule (the host shows a ▾ button at its right
 * edge while `hasList`), opens the list (button, Alt+↓) with its own keyboard (↑ ↓ Home End
 * PageUp PageDown, Enter picks, Esc closes, Tab picks and moves right, Shift+Tab picks and moves
 * left, as in Excel) and checks typed values against the rule as Excel does: a value outside
 * the list, or an empty one when the rule does not ignore blanks (`allowBlank: false`), is
 * refused by `stop`; `warning` and `information` ask the host's `confirm` (Excel's Yes / No /
 * Cancel and OK / Cancel dialogs; without `confirm` they write with a note), and a rule without
 * `showErrorMessage` accepts anything. A typed value missing from a `truncated` list is checked
 * against the whole source by the host (`transport.listAccepts`), as Excel checks the whole
 * range; a host without it accepts such a value. A rule that hides the in-cell arrow
 * (`arrowHidden`, Excel's `showDropDown="1"`) checks typed values the same way but offers no
 * list: `hasList` is false, so the host shows no ▾ button, and Alt+↓ does not open it (the key is
 * still handled, so the selection stays on the cell, as in Excel). A picked
 * value is written by the host's `write` (`editorPickWrite` types it through the cell editor).
 *
 * `allows` is the cell editor's `validate` callback (`CellEditorOptions.validate`).
 *
 * Framework-free: the rule, the open state and the highlighted index are plain state announced
 * through `onChange`; the host calls `refresh()` when the active cell, the sheet, the file
 * version, editability or the file changes, and keeps the popover's DOM.
 */
import type { ListValidationTransport, SpreadsheetValidationList } from "./editTransport.js";

/** The modifier state and key of a keyboard event (a DOM `KeyboardEvent` fits). */
export interface ListValidationKey {
  key: string;
  altKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey?: boolean;
}

/** Where the selection goes after a pick: Tab right, Shift+Tab left, Enter or a click nowhere. */
export type ListPickMove = "right" | "left" | null;

/**
 * Excel's error alert of a rule, for the host's dialog: `stop` offers Retry / Cancel,
 * `warning` "Continue?" with Yes / No / Cancel, `information` OK / Cancel. `title` is the
 * rule's `errorTitle` (null: the host's default title), `message` its error text or the
 * host's `defaultMessage()`.
 */
export interface ListConfirm {
  style: "stop" | "warning" | "information";
  title: string | null;
  message: string;
  /** The typed value the alert is about. */
  value: string;
}

/**
 * The owner's answer: `yes` / `ok` write the value; `no` / `retry` keep the editor open on the
 * typed text; `cancel` closes the editor without writing (the cell keeps its value).
 */
export type ListConfirmAnswer = "yes" | "no" | "ok" | "retry" | "cancel";

export interface ListValidationState {
  /** The active cell's rule; null: none, or not read yet. */
  readonly rule: SpreadsheetValidationList | null;
  readonly open: boolean;
  /** The highlighted item. */
  readonly index: number;
}

export interface ListValidationOptions {
  transport: ListValidationTransport;
  /** Whether the host can reach the file now (rules are read only then). Default: always. */
  hasFile?: () => boolean;
  sheetName: () => string | undefined;
  /** The version the tiles were read from; the rules are read again when it changes. */
  fileVersion: () => string | undefined;
  active: () => { row: number; col: number };
  /** A file the owner may edit (a list is no use in a read-only grid). */
  editable: () => boolean;
  /** The text of the active cell: the list opens on it. */
  currentText: () => string;
  /**
   * Writes a picked value into the active cell as one owner edit, then moves the selection
   * (`move`: Tab and Shift+Tab); false when it was not written.
   */
  write: (value: string, move?: ListPickMove) => Promise<boolean> | boolean;
  /** The grid's language: the source cells' numbers and dates are shown in it. */
  locale?: () => string | undefined;
  /** Shows a refusal (`warn`) or a note (`ok`); `text` is the rule's own message or `defaultMessage()`. */
  notify: (text: string, tone: "ok" | "warn") => void;
  /** The text for a value outside the list when the rule has none of its own. */
  defaultMessage: () => string;
  /**
   * Excel's error alert as a dialog the host shows (`ListConfirm`); resolves with the owner's
   * answer. Absent: `stop` refuses with `notify`, `warning` and `information` write with a note.
   */
  confirm?: (alert: ListConfirm) => Promise<ListConfirmAnswer> | ListConfirmAnswer;
}

export interface ListValidation {
  state(): ListValidationState;
  /** Calls `fn` after every state change; returns the unsubscribe. */
  onChange(fn: (s: ListValidationState) => void): () => void;
  /** Whether the active cell's rule has values to offer (never for a rule with `arrowHidden`). */
  hasList(): boolean;
  /** Reads the active cell's rule again (the list closes and the previous rule is dropped first); a late answer is dropped. */
  refresh(): Promise<void>;
  /** The rule of cell (row, col) of `sheet`, cached per file version; never rejects. */
  lookup(sheet: string, row: number, col: number): Promise<SpreadsheetValidationList | null>;
  /** Opens the list on the cell's value; false when there is no list. */
  show(): boolean;
  close(): void;
  toggle(): void;
  /** Highlights item `i` (pointer hover). */
  setIndex(i: number): void;
  /** Moves the highlight by `delta`, kept inside the list. */
  move(delta: number): void;
  /** Writes item `i`'s underlying value (a date goes in as its number), then moves (`move`); the list closes. */
  pick(i: number, move?: ListPickMove): Promise<void>;
  /** Grid keys while the list could be involved; true when handled (the host prevents the default). */
  handleKey(e: ListValidationKey): boolean;
  /**
   * Whether `value`, typed into cell (row, col) of `sheet`, may be written (the cell editor's
   * `validate`): true writes, false keeps the editor open, `"cancel"` closes it unwritten.
   */
  allows(sheet: string, row: number, col: number, value: string): Promise<boolean | "cancel"> | boolean;
}

/** At most this many cells' rules are kept per file version. */
export const VALIDATION_CACHE_LIMIT = 400;

/** The item a list opens on: the cell's text among the shown items or the underlying values, else the first. */
export function listIndexOf(rule: Pick<SpreadsheetValidationList, "items" | "values">, text: string): number {
  const current = Math.max(rule.items.indexOf(text), rule.values ? rule.values.indexOf(text) : -1);
  return current >= 0 ? current : 0;
}

/**
 * What the rule says of a typed value: `ok` (written, nothing shown), `note` (written after the
 * owner's answer, or with the message shown; `warn` for a warning rule), or `refuse` (not
 * written, the message shown). Formulas are never checked; an empty value only when the rule
 * does not ignore blanks (`allowBlank: false`, Excel's "Ignore blank" off); the list match
 * ignores case, as Excel's; a truncated list cannot prove a value is outside it
 * (`settleTruncated` asks the host first).
 */
export type ListVerdict = { kind: "ok" } | { kind: "note"; message: string | null; warn: boolean } | { kind: "refuse"; message: string | null };

/** The verdict of `rule` on `value`; `message` null means the host's default text. */
export function listVerdict(rule: SpreadsheetValidationList | null, value: string): ListVerdict {
  const text = value.trim();
  if (text.startsWith("=")) return { kind: "ok" };
  if (!rule || !rule.showErrorMessage) return { kind: "ok" };
  if (!text) return rule.allowBlank ? { kind: "ok" } : outside(rule);
  const low = text.toLowerCase();
  if (rule.items.some((v) => v === text || v.toLowerCase() === low) || rule.values?.includes(text)) return { kind: "ok" };
  if (rule.truncated) return { kind: "ok" };
  return outside(rule);
}

/** A value the rule does not allow: refused by `stop`, a note otherwise. */
function outside(rule: SpreadsheetValidationList): ListVerdict {
  if (rule.errorStyle === "stop") return { kind: "refuse", message: rule.error };
  return { kind: "note", message: rule.error, warn: rule.errorStyle === "warning" };
}

/**
 * `rule` with its `truncated` mark settled for `value`: when the value is missing from the
 * offered items of a truncated list, `accepts` (the host's whole-source check) decides. In the
 * source: null (nothing left to check, `listVerdict` passes it); not in it: the rule without
 * the mark, so `listVerdict` judges it outside. No `accepts`, or a failing one: the rule as it is
 * (a truncated list cannot prove a value is outside it).
 */
export async function settleTruncated(
  rule: SpreadsheetValidationList | null,
  value: string,
  accepts: ((value: string) => Promise<boolean | null>) | undefined,
): Promise<SpreadsheetValidationList | null> {
  if (!rule?.truncated || !accepts || !value.trim() || listVerdict({ ...rule, truncated: false }, value).kind === "ok") return rule;
  let found: boolean | null;
  try {
    found = await accepts(value.trim());
  } catch {
    return rule;
  }
  if (found === true) return null;
  return found === false ? { ...rule, truncated: false } : rule;
}

/** The notice key when a picked value cannot be typed into the cell (the editor is busy). */
export type ListPickNoticeKey = "canvas_edit_busy_notice";

/**
 * A `write` that types the picked value into the active cell through the cell editor: the same
 * owner edit (busy state, version, undo) as typing. When the editor cannot open, `busy` shows
 * why and nothing is written.
 */
export function editorPickWrite(
  editor: { open(initial: string): boolean; commit(move?: ListPickMove): Promise<unknown> },
  busy: (key: ListPickNoticeKey) => void,
): (value: string, move?: ListPickMove) => Promise<boolean> {
  return async (value, move = null) => {
    if (!editor.open(value)) {
      busy("canvas_edit_busy_notice");
      return false;
    }
    await editor.commit(move);
    return true;
  };
}

export function createListValidation(o: ListValidationOptions): ListValidation {
  let s: ListValidationState = { rule: null, open: false, index: 0 };
  const listeners = new Set<(s: ListValidationState) => void>();
  function set(patch: Partial<ListValidationState>) {
    s = { ...s, ...patch };
    for (const fn of listeners) fn(s);
  }

  let cache = new Map<string, Promise<SpreadsheetValidationList | null>>();
  let cacheVersion: string | undefined;
  const hasFile = () => o.hasFile?.() ?? true;

  function lookup(sheet: string, row: number, col: number): Promise<SpreadsheetValidationList | null> {
    const version = o.fileVersion();
    if (!hasFile() || !version || !o.editable()) return Promise.resolve(null);
    if (version !== cacheVersion) {
      cache = new Map();
      cacheVersion = version;
    }
    const key = `${sheet}\u0000${row}\u0000${col}`;
    let hit = cache.get(key);
    if (!hit) {
      if (cache.size >= VALIDATION_CACHE_LIMIT) cache.clear();
      // Wrapped so even a synchronous throw (no host, a mocked transport) reads as "no rule".
      hit = Promise.resolve()
        .then(() => o.transport.readValidationList(sheet, row, col, o.locale?.()))
        .catch(() => null);
      cache.set(key, hit);
    }
    return hit;
  }

  // A rule with its arrow hidden is still checked (`allows`) but offers no list.
  const hasList = () => !!s.rule && !s.rule.arrowHidden && s.rule.items.length > 0;

  let seq = 0;
  async function refresh() {
    const mine = ++seq;
    const { row, col } = o.active();
    const sheet = o.sheetName();
    close();
    // The previous cell's rule must not stay offered while this one is read.
    if (s.rule) set({ rule: null });
    if (!sheet) return;
    const found = await lookup(sheet, row, col);
    if (mine === seq) set({ rule: found });
  }

  function close() {
    if (s.open) set({ open: false });
  }

  function show(): boolean {
    if (!hasList()) return false;
    set({ index: listIndexOf(s.rule!, o.currentText()), open: true });
    return true;
  }

  function toggle() {
    if (s.open) close();
    else show();
  }

  function setIndex(i: number) {
    if (i !== s.index) set({ index: i });
  }

  function move(delta: number) {
    const n = s.rule?.items.length ?? 0;
    if (n) setIndex(Math.max(0, Math.min(n - 1, s.index + delta)));
  }

  async function pick(i: number, move: ListPickMove = null) {
    // The underlying value: a date goes in as its number and takes the target cell's format.
    const value = s.rule?.values?.[i] ?? s.rule?.items[i];
    close();
    if (value === undefined) return;
    await o.write(value, move);
  }

  function handleKey(e: ListValidationKey): boolean {
    if (!s.open) {
      // Alt+↓ on a validated cell is the list's key: it opens the list, or, with the arrow
      // hidden (or no values), does nothing; it never moves the selection (Excel).
      if (e.altKey && !e.ctrlKey && !e.metaKey && e.key === "ArrowDown") return show() || !!s.rule;
      return false;
    }
    switch (e.key) {
      case "ArrowDown":
        move(1);
        return true;
      case "ArrowUp":
        move(-1);
        return true;
      case "Home":
        setIndex(0);
        return true;
      case "End":
        setIndex(Math.max(0, (s.rule?.items.length ?? 1) - 1));
        return true;
      case "PageDown":
        move(8);
        return true;
      case "PageUp":
        move(-8);
        return true;
      case "Enter":
        void pick(s.index);
        return true;
      case "Escape":
        close();
        return true;
      case "Tab":
        // Excel: Tab takes the highlighted item and moves on (Shift+Tab to the left).
        void pick(s.index, e.shiftKey ? "left" : "right");
        return true;
      default:
        // Any other key goes on to the grid (typing a value closes the list).
        if (e.key.length === 1 || e.key === "Delete" || e.key === "Backspace" || e.key === "F2") close();
        return false;
    }
  }

  /** The host's whole-source check of cell (row, col) of `sheet`, when it has one. */
  function wholeSource(sheet: string, row: number, col: number) {
    const ask = o.transport.listAccepts;
    return ask ? (value: string) => ask.call(o.transport, sheet, row, col, value, o.locale?.()) : undefined;
  }

  function allows(sheet: string, row: number, col: number, value: string): Promise<boolean | "cancel"> | boolean {
    if (value.trim().startsWith("=")) return true;
    return lookup(sheet, row, col)
      .then((r) => settleTruncated(r, value, wholeSource(sheet, row, col)))
      .then(async (r): Promise<boolean | "cancel"> => {
      const v = listVerdict(r, value);
      if (v.kind === "ok") return true;
      const message = v.message ?? o.defaultMessage();
      const style = v.kind === "refuse" ? "stop" : v.warn ? "warning" : "information";
      if (o.confirm) {
        let answer: ListConfirmAnswer;
        try {
          answer = await o.confirm({ style, title: r?.errorTitle ?? null, message, value });
        } catch {
          // A dialog that failed is a Cancel: nothing is written.
          answer = "cancel";
        }
        if (answer === "cancel") return "cancel";
        // Only Yes (warning) and OK (information) write; a stop rule never does.
        return style !== "stop" && (answer === "yes" || answer === "ok");
      }
      if (v.kind === "refuse") {
        o.notify(message, "warn");
        return false;
      }
      o.notify(message, v.warn ? "warn" : "ok");
      return true;
    });
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    hasList,
    refresh,
    lookup,
    show,
    close,
    toggle,
    setIndex,
    move,
    pick,
    handleKey,
    allows,
  };
}
