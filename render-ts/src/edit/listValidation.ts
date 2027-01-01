/**
 * List data validation of a grid, headless. The host reads the rule that covers a cell
 * (`transport.readValidationList`: an inline list, a range or a defined name, at most 10,000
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
 * The other kinds of data validation (numbers, dates, lengths, formulas) come with `transport.readCellRule` and
 * `transport.cellAllows`: a typed value that the host says is not allowed gets the same alerts, and the active cell's
 * input message is in the state (`message`). What the host cannot tell is written.
 *
 * `allows` is the cell editor's `validate` callback (`CellEditorOptions.validate`).
 *
 * Framework-free: the rule, the open state and the highlighted index are plain state announced
 * through `onChange`; the host calls `refresh()` when the active cell, the sheet, the file
 * version, editability or the file changes, and keeps the popover's DOM.
 */
import { numbersOf, readTyped, type OfficeLocale } from "./numberLocale.js";
import { IDLE_WAIT_MS } from "./editHistory.js";
import type { CellRule } from "./dataValidation.js";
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
  /** The active cell's rule; null: none, or not read yet. Of an older version while it is read again. */
  readonly rule: SpreadsheetValidationList | null;
  readonly open: boolean;
  /** The highlighted item. */
  readonly index: number;
  /** The input message of the active cell's rule, of any kind. */
  readonly message: { title: string; text: string } | null;
}

export interface ListValidationOptions {
  transport: ListValidationTransport;
  /** Whether the host can reach the file now (rules are read only then). Default: always. */
  hasFile?: () => boolean;
  /** What the file is now, and how often this session moved cells of a sheet (`WritePlaceOptions`): the list is lost with its cell. */
  fileMark?: () => string;
  cellsMoved?: (sheet: string) => number;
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
  locale?: () => OfficeLocale | undefined;
  /** Shows a refusal (`warn`) or a note (`ok`); `text` is the rule's own message or `defaultMessage()`. */
  notify: (text: string, tone: "ok" | "warn") => void;
  /** The text for a value that is not allowed when the rule has none of its own; `list`: it is not in a list. */
  defaultMessage: (list: boolean) => string;
  /**
   * Excel's error alert as a dialog the host shows (`ListConfirm`); resolves with the owner's
   * answer. Absent: `stop` refuses with `notify`, `warning` and `information` write with a note.
   */
  confirm?: (alert: ListConfirm) => Promise<ListConfirmAnswer> | ListConfirmAnswer;
  /**
   * Alt+↓ came while the cell's rule was being read (`handleKey` took it), and the cell has none:
   * what the key does then, as when `handleKey` answers false.
   */
  noList?: (e: ListValidationKey) => void;
}

export interface ListValidation {
  state(): ListValidationState;
  /** Calls `fn` after every state change; returns the unsubscribe. */
  onChange(fn: (s: ListValidationState) => void): () => void;
  /** Whether the active cell's rule has values to offer (never for a rule with `arrowHidden`). */
  hasList(): boolean;
  /**
   * Reads the active cell's rule again; a late answer is dropped. Another cell than before: the
   * list closes and the previous rule is dropped first. The same cell (the
   * file has a new version by a write of this session that moved no cells): both stay until the
   * answer, so a list just opened does not close under the keys. It closes when the marked item is
   * no longer in it.
   */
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
  /**
   * Tells `allows` whose check it runs (the cell editor's `checkOf`), so the alert is shown only
   * while the editor waits for it. When the user went on, a value outside the list is refused
   * without the alert: the text goes back into its cell, and the alert comes when it is committed
   * there. Without it every check is taken as waited for.
   */
  follow(checkOf: (sheet: string, row: number, col: number, value: string) => "open" | "left" | "gone"): void;
}

/** At most this many cells' rules are kept per file version. */
export const VALIDATION_CACHE_LIMIT = 400;

/** The number `text` is typed for in `locale`; null when it is none, or a date or an amount the host reads. */
function typedNumber(text: string, locale: OfficeLocale): number | null {
  // `0123` is a code.
  return /^[-+]?0\d+$/.test(text.trim()) ? null : readTyped(text, numbersOf(locale));
}

/** Item `i` of a rule and a typed text: the same number, or the text it shows or is written with. */
function sameItem(rule: Pick<SpreadsheetValidationList, "items" | "values">, i: number, text: string, typed: number | null, locale: OfficeLocale): boolean {
  const written = rule.values?.[i] ?? rule.items[i];
  if (rule.items[i].toLowerCase() === text.toLowerCase() || written === text) return true;
  // `12.345` for a cell that shows `12,345`: the digits of a number in a text cell, no typed number.
  const digits = written !== rule.items[i] && numbersOf(locale).decimal === "," && /^-?\d+\.\d+$/.test(written);
  return !digits && typed !== null && typedNumber(written, locale) === typed;
}

/** The item a list opens on: the cell's text among the shown items or the underlying values, else the first. */
export function listIndexOf(rule: Pick<SpreadsheetValidationList, "items" | "values">, text: string, locale: OfficeLocale = "en"): number {
  // The text itself first: `1.10` and `1.1` can be two texts of a list.
  const exact = Math.max(rule.items.indexOf(text), rule.values?.indexOf(text) ?? -1);
  if (exact >= 0) return exact;
  const typed = typedNumber(text, locale);
  return Math.max(0, rule.items.findIndex((_, i) => sameItem(rule, i, text, typed, locale)));
}

/**
 * What the rule says of a typed value: `ok` (written, nothing shown), `note` (written after the
 * owner's answer, or with the message shown; `warn` for a warning rule), or `refuse` (not
 * written, the message shown). Formulas are never checked; an empty value only when the rule
 * does not ignore blanks (`allowBlank: false`, Excel's "Ignore blank" off); numbers match by
 * their value as typed in `locale`, texts whatever their case, as Excel's; a truncated list cannot prove a value is outside it
 * (`settleTruncated` asks the host first).
 */
export type ListVerdict = { kind: "ok" } | { kind: "note"; message: string | null; warn: boolean } | { kind: "refuse"; message: string | null };

/** The verdict of `rule` on `value`; `message` null means the host's default text. */
export function listVerdict(rule: SpreadsheetValidationList | null, value: string, locale: OfficeLocale = "en"): ListVerdict {
  const text = value.trim();
  if (text.startsWith("=")) return { kind: "ok" };
  if (!rule || !rule.showErrorMessage) return { kind: "ok" };
  if (!text) return rule.allowBlank ? { kind: "ok" } : outside(rule);
  const typed = typedNumber(text, locale);
  if (rule.items.some((_, i) => sameItem(rule, i, text, typed, locale))) return { kind: "ok" };
  if (rule.truncated) return { kind: "ok" };
  return outside(rule);
}

/** A value the rule does not allow: refused by `stop`, a note otherwise. */
function outside(rule: Pick<SpreadsheetValidationList, "errorStyle" | "error">): ListVerdict {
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
  locale: OfficeLocale = "en",
): Promise<SpreadsheetValidationList | null> {
  if (!rule?.truncated || !accepts || !value.trim() || listVerdict({ ...rule, truncated: false }, value, locale).kind === "ok") return rule;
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

const MODIFIERS = new Set(["Alt", "AltGraph", "Shift", "Control", "Meta", "CapsLock"]);

const cacheKey = (sheet: string, row: number, col: number) => `${sheet}\u0000${row}\u0000${col}`;

/** `read`, or a failure when it has not answered within `IDLE_WAIT_MS`; `late` is called then. */
async function inTime<T>(read: Promise<T>, late: () => void): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const silence = new Promise<never>((_, reject) => {
    timer = setTimeout(() => {
      late();
      reject(new Error("the cell's validation rule could not be read in time"));
    }, IDLE_WAIT_MS);
  });
  try {
    return await Promise.race([read, silence]);
  } finally {
    clearTimeout(timer);
  }
}

export function createListValidation(o: ListValidationOptions): ListValidation {
  let s: ListValidationState = { rule: null, open: false, index: 0, message: null };
  const listeners = new Set<(s: ListValidationState) => void>();
  function set(patch: Partial<ListValidationState>) {
    s = { ...s, ...patch };
    for (const fn of listeners) fn(s);
  }

  let checkOf: Parameters<ListValidation["follow"]>[0] = () => "open";
  let cache = new Map<string, Promise<SpreadsheetValidationList | null>>();
  let rules = new Map<string, Promise<CellRule | null>>();
  let cacheVersion: string | undefined;
  const hasFile = () => o.hasFile?.() ?? true;
  const localeKey = () => JSON.stringify(o.locale?.() ?? null);

  /** What `read` answers for a cell, kept in `of()` for this version of the file; never rejects. */
  function kept<T>(of: () => Map<string, Promise<T | null>>, read: () => Promise<T | null> | undefined, sheet: string, row: number, col: number): Promise<T | null> {
    const version = o.fileVersion();
    if (!hasFile() || !version || !o.editable()) return Promise.resolve(null);
    // The values are written with the signs of the grid: with other ones they are other numbers.
    const written = `${version}\u0000${localeKey()}`;
    if (written !== cacheVersion) {
      cache = new Map();
      rules = new Map();
      cacheVersion = written;
    }
    const key = cacheKey(sheet, row, col);
    const all = of();
    let hit = all.get(key);
    if (!hit) {
      if (all.size >= VALIDATION_CACHE_LIMIT) all.clear();
      // Wrapped so even a synchronous throw (no host, a mocked transport) reads as "no rule".
      hit = Promise.resolve()
        .then(async () => (await read()) ?? null)
        .catch(() => null);
      all.set(key, hit);
    }
    return hit;
  }
  const lookup = (sheet: string, row: number, col: number) => kept(() => cache, () => o.transport.readValidationList(sheet, row, col, o.locale?.()), sheet, row, col);
  const ruleAt = (sheet: string, row: number, col: number) => kept(() => rules, () => o.transport.readCellRule?.(sheet, row, col, o.locale?.()), sheet, row, col);

  /** The input message of the active cell. */
  async function readMessage(mine: number, sheet: string, row: number, col: number) {
    const rule = (await ruleAt(sheet, row, col))?.rule;
    if (mine !== seq) return;
    const message = rule?.showInput && (rule.prompt || rule.promptTitle) ? { title: rule.promptTitle, text: rule.prompt } : null;
    if (JSON.stringify(message) !== JSON.stringify(s.message)) set({ message });
  }

  /** The rule of a cell that has no list, when it does not allow `value`. */
  async function refusing(sheet: string, row: number, col: number, value: string) {
    if (!o.transport.cellAllows) return null;
    const rule = (await ruleAt(sheet, row, col))?.rule;
    if (!rule?.showError || rule.kind === "any" || rule.kind === "list") return null;
    const allowed = await o.transport.cellAllows(sheet, row, col, value, o.locale?.()).catch(() => null);
    return allowed === false ? { errorStyle: rule.errorStyle, errorTitle: rule.errorTitle || null, error: rule.error || null } : null;
  }

  // A rule with its arrow hidden is still checked (`allows`) but offers no list.
  const hasList = () => !!s.rule && !s.rule.arrowHidden && s.rule.items.length > 0;

  let seq = 0;
  /** The cell the rule is of, or is being read for. */
  let place = "";
  let reading = false;
  /** Alt+↓ pressed while the rule is read: answered with it. */
  let wish: ListValidationKey | null = null;
  const placeNow = () => JSON.stringify([o.fileMark?.(), o.cellsMoved?.(o.sheetName() ?? ""), o.sheetName(), o.active().row, o.active().col, localeKey()]);
  async function refresh() {
    const mine = ++seq;
    const { row, col } = o.active();
    const sheet = o.sheetName();
    const now = placeNow();
    if (now !== place || !sheet) {
      close();
      // The previous cell's rule must not stay offered while this one is read.
      if (s.rule || s.message) set({ rule: null, message: null });
    }
    place = now;
    reading = !!sheet;
    if (!sheet) return;
    void readMessage(mine, sheet, row, col);
    const found = await lookup(sheet, row, col);
    if (mine !== seq) return;
    reading = false;
    const marked = s.open ? s.rule?.items[s.index] : undefined;
    set({ rule: found });
    if (s.open) {
      const at = hasList() ? found!.items.indexOf(marked!) : -1;
      if (at < 0) close();
      else setIndex(at);
    }
    const key = wish;
    wish = null;
    if (key && !s.open && !show() && !s.rule) o.noList?.(key);
  }

  function close() {
    wish = null;
    if (s.open) set({ open: false });
  }

  function show(): boolean {
    if (!hasList()) return false;
    set({ index: listIndexOf(s.rule!, o.currentText(), o.locale?.()), open: true });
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
    // Other cells are in its place, and the host has not said so yet.
    if (placeNow() !== place) return void refresh();
    // The underlying value: a date goes in as its number and takes the target cell's format.
    const value = s.rule?.values?.[i] ?? s.rule?.items[i];
    close();
    if (value === undefined) return;
    await o.write(value, move);
  }

  function handleKey(e: ListValidationKey): boolean {
    // Pressed after Alt+↓: the list is not wanted any more.
    if (!MODIFIERS.has(e.key)) wish = null;
    const asks = e.altKey && !e.ctrlKey && !e.metaKey && e.key === "ArrowDown";
    // The selection moved and the host has not said so yet: the list is another cell's.
    if ((s.open || asks) && placeNow() !== place) void refresh();
    if (!s.open) {
      // Alt+↓ on a validated cell is the list's key: it opens the list, or, with the arrow
      // hidden (or no values), does nothing; it never moves the selection (Excel).
      if (!asks) return false;
      if (show() || s.rule) return true;
      if (reading) wish = e;
      return reading;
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
    const read = lookup(sheet, row, col).then(async (list) => {
      const other = list ? null : await refusing(sheet, row, col, value);
      if (other) return { rule: other, v: outside(other), list: false };
      const rule = await settleTruncated(list, value, wholeSource(sheet, row, col), o.locale?.());
      return { rule, v: listVerdict(rule, value, o.locale?.()), list: true };
    });
    const late = () => [cache, rules].forEach((all) => all.delete(cacheKey(sheet, row, col)));
    return inTime(read, late).then(async ({ rule: r, v, list }): Promise<boolean | "cancel"> => {
      if (v.kind === "ok") return true;
      const whose = o.confirm ? checkOf(sheet, row, col, value) : "open";
      if (whose !== "open") return whose === "left" ? false : "cancel";
      const message = v.message ?? o.defaultMessage(list);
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
    follow: (of) => void (checkOf = of),
  };
}
