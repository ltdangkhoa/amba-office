/**
 * The cell format of a grid, headless: the rules a format bar needs for a spreadsheet and the
 * state behind it.
 *
 * Rules (pure):
 * - the presets a bar offers (number presets and number codes, date and time codes, borders,
 *   alignments, built-in cell style names) as data with label keys and icons;
 * - which number entry a cell's format is (`numberEntry`), and whether a typed code would be
 *   refused (`numberCodeProblem`);
 * - the `FormatAction` a picked control asks for (`cellFormatAction`);
 * - the readout patched at once for an action (`patchedCellFormat`), so the bar answers before
 *   the host's tiles reload.
 *
 * State (`createCellFormat`):
 * - the active cell's format, read through the transport a short delay after the active cell,
 *   the sheet or the file version changed (a late answer is dropped);
 * - an action is one owner write on every selected area through the host's writer, with one
 *   undo step: undo reverts the write's revision, redo runs the action again;
 * - the format painter: armed on a selection, the next pointer release applies that selection's
 *   formats to the selection then made; locked (Excel's double-click on the painter) it stays
 *   on across pastes until Esc or another click on the painter;
 * - the custom number code dialog (open, preview, apply);
 * - the format keys (⌘B, ⌘I, ⌘U, ⌘⇧! # $ %; see `formatKeyAction`), refused while the grid is
 *   read-only.
 *
 * Framework-free: labels are keys for the host to translate; the host builds its own bar
 * controls from these rules and the state (announced through `onChange`).
 */
import { numbersOf, shortDateOf, type OfficeLocale } from "./numberLocale.js";
import { busyNow } from "./busyNow.js";
import { cutText } from "../wholeText.js";
import type { CellRect } from "../grid/geometry.js";
import type { BorderPreset, CellFormatTransport, FormatAction, NumberKind, NumberPreset, SpreadsheetCellFormat, SpreadsheetNumberPreview } from "./editTransport.js";
import { formatKeyAction, type EditOpsKey } from "./editOps.js";
import type { EditWriter } from "./pasteFlow.js";
import { cellsLeft, cellsPlace, placeHolds, placeLostKey, type WritePlace } from "./writePlace.js";

/** The label keys of the presets below. */
export type CellFormatLabelKey =
  | "fmt_border_bottom"
  | "fmt_border_top"
  | "fmt_border_left"
  | "fmt_border_right"
  | "fmt_border_none"
  | "fmt_border_all"
  | "fmt_border_outside"
  | "fmt_border_thick"
  | "fmt_num_general"
  | "fmt_num_number"
  | "fmt_num_accounting"
  | "fmt_num_accounting2"
  | "fmt_num_percent"
  | "fmt_num_date"
  | "fmt_num_text"
  | "fmt_num_integer"
  | "fmt_num_vnd"
  | "fmt_align_left"
  | "fmt_align_center"
  | "fmt_align_right"
  | "fmt_valign_top"
  | "fmt_valign_center"
  | "fmt_valign_bottom"
  | "fmt_style_normal"
  | "fmt_style_title"
  | "fmt_style_heading1"
  | "fmt_style_heading2"
  | "fmt_style_total"
  | "fmt_style_good"
  | "fmt_style_bad"
  | "fmt_style_neutral";

/** What a bar shows before the first readout (Excel's defaults). */
export const CELL_FORMAT_DEFAULTS = { fontName: "Calibri", fontSize: 11, hAlign: "general", vAlign: "bottom" } as const;

/** The border menu: preset, icon, label key. The first four are single sides, `none` starts the second group. */
export const BORDER_PRESETS: ReadonlyArray<readonly [BorderPreset, string, CellFormatLabelKey]> = [
  ["bottom", "mdi:border-bottom-variant", "fmt_border_bottom"],
  ["top", "mdi:border-top-variant", "fmt_border_top"],
  ["left", "mdi:border-left-variant", "fmt_border_left"],
  ["right", "mdi:border-right-variant", "fmt_border_right"],
  ["none", "mdi:border-none-variant", "fmt_border_none"],
  ["all", "mdi:border-all-variant", "fmt_border_all"],
  ["outside", "mdi:border-outside", "fmt_border_outside"],
  ["thickOutside", "mdi:border-style", "fmt_border_thick"],
];

/** The engine's number presets with their label keys, in menu order. */
export const NUMBER_PRESETS: ReadonlyArray<readonly [NumberPreset, CellFormatLabelKey]> = [
  ["general", "fmt_num_general"],
  ["number", "fmt_num_number"],
  ["accounting", "fmt_num_accounting"],
  ["accounting2", "fmt_num_accounting2"],
  ["percent", "fmt_num_percent"],
  ["date", "fmt_num_date"],
  ["text", "fmt_num_text"],
];

/** Number entries written as a format code rather than an engine preset: grouped integers and the dong. */
export const NUMBER_CODES: Array<[string, CellFormatLabelKey]> = [
  ["#,##0", "fmt_num_integer"],
  ['#,##0 "₫"', "fmt_num_vnd"],
];

/**
 * The date and time menu: common Vietnamese and international codes, each with its sample
 * (Thursday 5 March 2026 09:07:04, so day and month padding show) with English and with
 * Vietnamese month and day names. The engine renders the grid; its tests pin the same samples.
 */
export const DATE_CODES: Array<{ code: string; en: string; vi: string }> = [
  { code: "dd/mm/yyyy", en: "05/03/2026", vi: "05/03/2026" },
  { code: "d/m/yyyy", en: "5/3/2026", vi: "5/3/2026" },
  { code: "dd-mm-yyyy", en: "05-03-2026", vi: "05-03-2026" },
  { code: "yyyy-mm-dd", en: "2026-03-05", vi: "2026-03-05" },
  { code: "dd/mm/yy", en: "05/03/26", vi: "05/03/26" },
  { code: "d mmm yyyy", en: "5 Mar 2026", vi: "5 Thg3 2026" },
  { code: "dddd, d mmmm yyyy", en: "Thursday, 5 March 2026", vi: "Thứ Năm, 5 Tháng Ba 2026" },
  { code: '[$-42A]dddd, d "tháng" m "năm" yyyy', en: "Thứ Năm, 5 tháng 3 năm 2026", vi: "Thứ Năm, 5 tháng 3 năm 2026" },
  { code: "mm/yyyy", en: "03/2026", vi: "03/2026" },
  { code: "hh:mm", en: "09:07", vi: "09:07" },
  { code: "hh:mm:ss", en: "09:07:04", vi: "09:07:04" },
  { code: "dd/mm/yyyy hh:mm", en: "05/03/2026 09:07", vi: "05/03/2026 09:07" },
];

/** The Vietnamese short date: what the code dialog starts with on a non-date cell in Vietnamese. */
export const DATE_SEED = "dd/mm/yyyy";

/** Excel's short date of common locales (the language, or language-region, lower case). */
const SHORT_DATES: Record<string, string> = {
  vi: DATE_SEED,
  en: "m/d/yyyy",
  "en-us": "m/d/yyyy",
  "en-gb": "dd/mm/yyyy",
  "en-au": "d/mm/yyyy",
  "en-ca": "yyyy-mm-dd",
  "en-in": "dd-mm-yyyy",
  fr: "dd/mm/yyyy",
  "fr-ca": "yyyy-mm-dd",
  es: "dd/mm/yyyy",
  it: "dd/mm/yyyy",
  pt: "dd/mm/yyyy",
  de: "dd.mm.yyyy",
  ru: "dd.mm.yyyy",
  nl: "d-m-yyyy",
  ja: "yyyy/mm/dd",
  zh: "yyyy/m/d",
  ko: "yyyy-mm-dd",
  th: "d/m/yyyy",
  id: "dd/mm/yyyy",
};

/**
 * The short date code of `locale` (Excel's "Short Date" for it): with the signs of a person their
 * order and separator; of a language alone a known locale from the table,
 * else the order and separator `Intl` gives for the locale, else `DATE_SEED`.
 */
export function shortDateCode(locale: OfficeLocale | undefined): string {
  if (typeof locale === "object") return shortDateOf(numbersOf(locale));
  const tag = (locale ?? "").trim().toLowerCase().replace(/_/g, "-");
  if (!tag) return DATE_SEED;
  const known = SHORT_DATES[tag] ?? SHORT_DATES[tag.split("-")[0]];
  if (known) return known;
  try {
    const parts = new Intl.DateTimeFormat(tag, { year: "numeric", month: "2-digit", day: "2-digit", timeZone: "UTC" }).formatToParts(new Date(Date.UTC(2026, 2, 5)));
    const code = parts
      .map((p) => (p.type === "day" ? "dd" : p.type === "month" ? "mm" : p.type === "year" ? "yyyy" : p.type === "literal" ? p.value.replace(/[^\/.\- ]/g, "") : ""))
      .join("");
    return /^(dd|mm|yyyy)[/.\- ]+(dd|mm|yyyy)[/.\- ]+(dd|mm|yyyy)$/.test(code) ? code : DATE_SEED;
  } catch {
    return DATE_SEED;
  }
}

/** The menu value of the "other formats" entry: it opens the code dialog instead of writing. */
export const CUSTOM_NUMBER = "custom";

/** The prefix of a menu value that writes a format code (`code:#,##0`). */
export const NUMBER_CODE_PREFIX = "code:";

/** Horizontal alignments: value, icon, label key. */
export const H_ALIGNS: ReadonlyArray<readonly [string, string, CellFormatLabelKey]> = [
  ["left", "mdi:format-align-left", "fmt_align_left"],
  ["center", "mdi:format-align-center", "fmt_align_center"],
  ["right", "mdi:format-align-right", "fmt_align_right"],
];

/** Vertical alignments: value, icon, label key. */
export const V_ALIGNS: ReadonlyArray<readonly [string, string, CellFormatLabelKey]> = [
  ["top", "mdi:format-vertical-align-top", "fmt_valign_top"],
  ["center", "mdi:format-vertical-align-center", "fmt_valign_center"],
  ["bottom", "mdi:format-vertical-align-bottom", "fmt_valign_bottom"],
];

/** The icon of the horizontal alignment `h` (`general` and unknown values show left). */
export function hAlignIcon(h: string): string {
  return H_ALIGNS.find(([a]) => a === h)?.[1] ?? "mdi:format-align-left";
}

/** The icon of the vertical alignment `v` (unknown values show bottom, Excel's default). */
export function vAlignIcon(v: string): string {
  return V_ALIGNS.find(([a]) => a === v)?.[1] ?? "mdi:format-vertical-align-bottom";
}

/** Display names of Excel's built-in cell styles, by lower-case name (the file keeps the English name). */
const STYLE_KEYS: Record<string, CellFormatLabelKey> = {
  normal: "fmt_style_normal",
  title: "fmt_style_title",
  "heading 1": "fmt_style_heading1",
  "heading 2": "fmt_style_heading2",
  total: "fmt_style_total",
  good: "fmt_style_good",
  bad: "fmt_style_bad",
  neutral: "fmt_style_neutral",
};

/** The label key of a built-in cell style, or null (a custom style, or a built-in without a translation, shows its own name). */
export function cellStyleLabelKey(style: { name: string; builtin: boolean }): CellFormatLabelKey | null {
  return style.builtin ? (STYLE_KEYS[style.name.toLowerCase()] ?? null) : null;
}

/** A code compared the way Excel writes it (`#,##0\ "₫"` and `#,##0 "₫"` are the same format). */
export function sameNumberCode(a: string, b: string): boolean {
  return a.replace(/\\ /g, " ") === b.replace(/\\ /g, " ");
}

/** Why Excel would refuse the typed format code `c`, or null. */
export function numberCodeProblem(c: string): "empty" | "quote" | null {
  if (!c.trim()) return "empty";
  // A quoted literal stays open when the quotes (not escaped by a backslash) are odd.
  return (c.replace(/\\./g, "").match(/"/g) ?? []).length % 2 ? "quote" : null;
}

/** The number kind a preset reads back as. */
export function numberKindOf(p: NumberPreset): NumberKind {
  return p === "accounting2" ? "accounting" : p;
}

/**
 * The number menu entry the readout's format is: a preset, `code:<code>` for one of
 * `NUMBER_CODES`, or null (a custom format). Codes first: `#,##0` also reads back as kind
 * `number`. Accounting with decimals is `accounting2`.
 */
export function numberEntry(f: Pick<SpreadsheetCellFormat, "numFormat" | "numberKind"> | null): string | null {
  const code = f?.numFormat ?? "";
  const byCode = NUMBER_CODES.find(([c]) => sameNumberCode(c, code));
  if (byCode) return NUMBER_CODE_PREFIX + byCode[0];
  const kind = f?.numberKind ?? "general";
  if (kind === "custom") return null;
  const preset = NUMBER_PRESETS.find(([p]) => numberKindOf(p) === kind && (p !== "accounting2" || /\.0/.test(code)) && (p !== "accounting" || !/\.0/.test(code)));
  return preset ? preset[0] : null;
}

/**
 * The action of control `id` (with the picked `value`) for the readout `f`; null when there is
 * nothing to do. Ids: `font`, `size` (1–409, halves, a comma reads as a point), the toggles
 * `bold` `italic` `underline` `strike` `wrap` (against the readout), `fontColor` and `fill`
 * (empty: automatic / none), `align`, `valign`, `merge` (unmerge on a merged cell), `borders`,
 * `number` and `date` (a preset or `code:<code>`; `custom` opens the dialog, so null),
 * `thousands`, `decimalsUp`, `decimalsDown`, `cellStyle`, `clear`.
 */
export function cellFormatAction(id: string, value: string | undefined, f: SpreadsheetCellFormat | null): FormatAction | null {
  switch (id) {
    case "font":
      return value?.trim() ? { kind: "style", style: { font: cutText(value.trim(), 31) } } : null;
    case "size": {
      const n = Number(String(value ?? "").replace(",", "."));
      return Number.isFinite(n) && n >= 1 && n <= 409 ? { kind: "style", style: { size: Math.round(n * 2) / 2 } } : null;
    }
    case "bold":
    case "italic":
    case "underline":
    case "strike":
    case "wrap":
      return { kind: "style", style: { [id]: !f?.[id] } };
    case "fontColor":
      return value === undefined ? null : { kind: "style", style: { font_color: value || "auto" } };
    case "fill":
      return value === undefined ? null : { kind: "style", style: { fill: value || "none" } };
    case "align":
      return value ? { kind: "style", style: { align: value } } : null;
    case "valign":
      return value ? { kind: "style", style: { valign: value } } : null;
    case "merge":
      return f?.merged ? { kind: "unmerge" } : { kind: "merge" };
    case "borders":
      return value ? { kind: "border", preset: value as BorderPreset } : null;
    case "number":
    case "date":
      if (!value || value === CUSTOM_NUMBER) return null;
      if (value.startsWith(NUMBER_CODE_PREFIX)) return { kind: "style", style: { num_format: value.slice(NUMBER_CODE_PREFIX.length) } };
      return { kind: "number", preset: value as NumberPreset };
    case "thousands":
      return { kind: "thousands" };
    case "decimalsUp":
      return { kind: "decimals", delta: 1 };
    case "decimalsDown":
      return { kind: "decimals", delta: -1 };
    case "cellStyle":
      return value ? { kind: "cellStyle", name: value } : null;
    case "clear":
      return { kind: "clear" };
    default:
      return null;
  }
}

/**
 * The readout after `a`, shown at once while the host writes (the next read replaces it). Only
 * what an action sets for sure is patched: style fields, a preset's number kind, an unmerge.
 */
export function patchedCellFormat(f: SpreadsheetCellFormat | null, a: FormatAction): SpreadsheetCellFormat | null {
  if (!f) return f;
  switch (a.kind) {
    case "style": {
      const s = a.style;
      return {
        ...f,
        ...(s.bold !== undefined ? { bold: s.bold } : {}),
        ...(s.italic !== undefined ? { italic: s.italic } : {}),
        ...(s.underline !== undefined ? { underline: s.underline } : {}),
        ...(s.strike !== undefined ? { strike: s.strike } : {}),
        ...(s.wrap !== undefined ? { wrap: s.wrap } : {}),
        ...(s.font ? { fontName: s.font } : {}),
        ...(s.size ? { fontSize: s.size } : {}),
        ...(s.font_color ? { fontColor: s.font_color === "auto" ? null : s.font_color } : {}),
        ...(s.fill ? { fill: s.fill === "none" ? null : s.fill } : {}),
        ...(s.align ? { hAlign: s.align } : {}),
        ...(s.valign ? { vAlign: s.valign } : {}),
      };
    }
    case "number":
      return { ...f, numberKind: numberKindOf(a.preset) };
    case "unmerge":
      return { ...f, merged: null };
    default:
      return f;
  }
}

/** How long the readout waits after the active cell moved (keyboard repeat stays cheap). */
export const CELL_FORMAT_READ_DELAY_MS = 60;

/** The cell format's state; a new object after every change. */
export interface CellFormatState {
  /** The active cell's format (null: not read yet). */
  readonly format: SpreadsheetCellFormat | null;
  /** The painter's source selection while it is armed. */
  readonly painter: CellRect | null;
  /** The armed painter stays on across pastes (Excel's double-click) until Esc or another click on it. */
  readonly painterLocked: boolean;
  /** The custom code dialog's starting code, or null when it is closed. */
  readonly customCode: string | null;
}

/** The notices the cell format reports (`fmt_merged_cleared` comes with `{ n }`). */
export type CellFormatNoticeKey = "canvas_edit_busy_notice" | "canvas_edit_conflict" | "canvas_cells_moved" | "fmt_merged_cleared" | "fmt_painter_armed";

export interface CellFormatOptions {
  transport: CellFormatTransport;
  writer: EditWriter;
  /** Whether there is a file to read and write (no read or preview otherwise). */
  hasFile: () => boolean;
  /** The sheet shown. */
  sheetName: () => string | undefined;
  /** What the file is now (`WritePlaceOptions.fileMark`): a change refuses a write that waited. */
  fileMark?: () => string;
  /** How often this session moved cells of a sheet (`WritePlaceOptions.cellsMoved`). */
  cellsMoved?: (sheet: string) => number;
  /** The grid's language (the readout and the preview format in it). */
  locale: () => OfficeLocale;
  /** The active cell (its format is read). */
  active: () => { row: number; col: number };
  /** The selection (the painter's source). */
  selection: () => CellRect;
  /** Every selected range (⌘-click); absent: only `selection`. An action covers all of them. */
  selections?: () => CellRect[];
  /** Whether the file may be edited at all (no reads, keys or bar otherwise). */
  editable: () => boolean;
  /** Read-only for now (another writer at work, a refused write's pause). */
  readOnly: () => boolean;
  /** A cell editor is open. */
  editing: () => boolean;
  /** A write is saving. */
  saving: () => boolean;
  /** `warn`: the notice is a refusal. */
  notify: (key: CellFormatNoticeKey, params?: Record<string, string | number>, warn?: boolean) => void;
  /**
   * Calls `fn` on the next pointer release anywhere (the selection the painter applies to is
   * then made); returns the unsubscribe. Absent: the painter arms but never applies.
   */
  onPointerUp?: (fn: () => void) => () => void;
  /** Overrides `CELL_FORMAT_READ_DELAY_MS`. */
  readDelayMs?: number;
  /**
   * The code the dialog starts with when opened from the date menu on a cell that is not a
   * date. Absent: the short date of `locale()` (`shortDateCode`; `dd/mm/yyyy` for Vietnamese).
   */
  dateSeed?: () => string;
}

export interface CellFormat {
  state(): CellFormatState;
  /** Calls `fn` after every state change; returns the unsubscribe. */
  onChange(fn: (s: CellFormatState) => void): () => void;
  /** Whether the bar shows at all (an editable file). */
  visible(): boolean;
  /** Whether the bar is greyed out (read-only, or a cell editor open). */
  disabled(): boolean;
  /** Whether an action may run now (editable, writable, no editor open, nothing saving). */
  canEdit(): boolean;
  /** Reads the active cell's format now (a late answer is dropped; a failure keeps the last readout). */
  refresh(): Promise<void>;
  /** Reads it after the read delay (restarted by every call): call when the active cell, the sheet or the file version changes. */
  schedule(): void;
  /** Writes `action` on every selected area as one owner edit and records its undo step; true when written. */
  apply(action: FormatAction): Promise<boolean>;
  /**
   * A control was picked: the painter (`value` `"lock"`: a double-click, it stays on), the custom
   * code dialog, or an action. True when written.
   */
  run(id: string, value?: string): Promise<boolean>;
  /**
   * The format keys and Esc (lets the painter go, never handled); true when handled (the default
   * is then prevented). While read-only a format key is taken and refused: nothing is written,
   * and the busy notice says why.
   */
  handleKey(e: EditOpsKey): boolean;
  /** Opens the custom code dialog on the cell's code; `seed`: the code shown when the cell is not a date. */
  openCustom(seed?: string): void;
  closeCustom(): void;
  /** The active cell under `code`, or null (no file or sheet, or the read failed). */
  previewCode(code: string): Promise<SpreadsheetNumberPreview | null>;
  /** Closes the dialog and writes `code` as the number format. */
  applyCustom(code: string): Promise<boolean>;
  /** Lets the painter go. */
  disarm(): void;
  /** Cells moved, here or outside: an armed painter whose source this session moved lets go. */
  cellsChanged(): void;
  /** Stops the pending read and the painter (the host is going away). */
  dispose(): void;
}

export function createCellFormat(o: CellFormatOptions): CellFormat {
  let s: CellFormatState = { format: null, painter: null, painterLocked: false, customCode: null };
  const listeners = new Set<(s: CellFormatState) => void>();
  function set(next: Partial<CellFormatState>) {
    s = { ...s, ...next };
    for (const fn of listeners) fn(s);
  }

  /** The sheet the open code dialog is about: its OK takes the selection of that moment, on this sheet only. */
  let codeSheet: string | undefined;

  const canEdit = () => o.editable() && !o.readOnly() && !o.editing() && !o.saving();

  /** True when nothing may start now; a busy file says so. */
  function refusedNow(): boolean {
    if (busyNow(o)) o.notify("canvas_edit_busy_notice");
    return !canEdit();
  }

  function openCustom(seed?: string) {
    if (refusedNow()) return;
    const own = s.format?.numFormat ?? "General";
    codeSheet = o.sheetName();
    set({ customCode: seed && s.format?.numberKind !== "date" ? seed : own });
  }
  function dateSeed(): string {
    return o.dateSeed?.() ?? shortDateCode(o.locale());
  }
  function closeCustom() {
    if (s.customCode !== null) set({ customCode: null });
  }
  async function previewCode(code: string): Promise<SpreadsheetNumberPreview | null> {
    const sheet = o.sheetName();
    if (!o.hasFile() || !sheet) return null;
    const { row, col } = o.active();
    try {
      return await o.transport.previewNumberFormat(sheet, row, col, code, o.locale());
    } catch {
      return null;
    }
  }

  let seq = 0;
  let timer: ReturnType<typeof setTimeout> | null = null;
  async function refresh() {
    const sheet = o.sheetName();
    if (!o.hasFile() || !sheet || !o.editable()) return;
    const { row, col } = o.active();
    const mine = ++seq;
    try {
      const f = await o.transport.readCellFormat(sheet, row, col, o.locale());
      if (mine === seq) set({ format: f });
    } catch {
      // The bar keeps the last readout; the grid shows the file's own error.
    }
  }
  function schedule() {
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => void refresh(), o.readDelayMs ?? CELL_FORMAT_READ_DELAY_MS);
  }

  async function apply(action: FormatAction): Promise<boolean> {
    const sheet = o.sheetName();
    if (!sheet || !canEdit()) {
      if (busyNow(o)) o.notify("canvas_edit_busy_notice");
      return false;
    }
    const areas = (o.selections?.() ?? [o.selection()]).map((r) => ({ firstRow: r.firstRow, firstCol: r.firstCol, lastRow: r.lastRow, lastCol: r.lastCol }));
    const before = s.format;
    set({ format: patchedCellFormat(before, action) });
    const send = () => o.writer.send((base) => o.transport.format(sheet, areas, action, base));
    const res = await send();
    if (!res) {
      set({ format: before });
      return false;
    }
    if (res.cleared) o.notify("fmt_merged_cleared", { n: res.cleared });
    let revision = res.revisionId;
    if (revision) {
      o.writer.record({
        sheet,
        cells: [],
        // A merge empties all but one cell of each area.
        ...(res.cleared ? { changes: areas } : {}),
        replay: async (side) => {
          if (side === "before") {
            const id = revision;
            return !!(id && (await o.writer.send((base) => o.transport.revertOwnerEdit(id, base))));
          }
          const again = await send();
          if (again) revision = again.revisionId;
          return !!again;
        },
      });
    }
    return true;
  }

  let unlisten: (() => void) | null = null;
  /** Bumped by every arm and let-go: a release's pending paste checks it is still the same arm. */
  let arms = 0;
  /** The painter's source cells: they may lie elsewhere after a change. */
  let paintAt: WritePlace | undefined;
  function disarm() {
    arms++;
    unlisten?.();
    unlisten = null;
    if (s.painter || s.painterLocked) set({ painter: null, painterLocked: false });
  }
  function arm(locked: boolean) {
    disarm();
    paintAt = cellsPlace(o);
    set({ painter: { ...o.selection() }, painterLocked: locked });
    unlisten = o.onPointerUp?.(onPaintUp) ?? null;
    o.notify("fmt_painter_armed");
  }
  /**
   * The selection the pointer just made takes the painter's formats. It runs after the grid's
   * own release has settled the selection, and only when the painter is still the same arm: a
   * release on the painter's own button (a second click lets it go) pastes nothing.
   */
  function onPaintUp() {
    const from = s.painter;
    if (!from) return;
    const mine = arms;
    setTimeout(() => {
      if (mine !== arms || !s.painter) return;
      const held = !paintAt || placeHolds(o, paintAt);
      if (!s.painterLocked || !held) disarm();
      if (held) void apply({ kind: "copyFormat", from });
      else if (paintAt) o.notify(placeLostKey(o, paintAt), undefined, true);
    }, 0);
  }
  /** This session moved the painter's source cells: it lets go, and says so when it was to stay on. */
  function cellsChanged() {
    if (!s.painter || !paintAt || !cellsLeft(o, paintAt)) return;
    const locked = s.painterLocked;
    disarm();
    if (locked) o.notify("canvas_cells_moved", undefined, true);
  }

  async function run(id: string, value?: string): Promise<boolean> {
    if (id === "painter") {
      if (value === "lock") {
        if (!refusedNow()) arm(true);
      } else if (s.painter) disarm();
      else if (!refusedNow()) arm(false);
      return false;
    }
    if ((id === "number" || id === "date") && value === CUSTOM_NUMBER) {
      openCustom(id === "date" ? dateSeed() : undefined);
      return false;
    }
    const action = cellFormatAction(id, value, s.format);
    return action ? apply(action) : false;
  }

  function handleKey(e: EditOpsKey): boolean {
    if (e.key === "Escape" && s.painter) {
      disarm();
      return false;
    }
    if (!o.editable() || o.editing()) return false;
    const k = formatKeyAction(e);
    if (!k) return false;
    e.preventDefault();
    // Busy: the key is refused before anything starts (no patch, no write).
    if (busyNow(o)) {
      if (!e.repeat) o.notify("canvas_edit_busy_notice");
      return true;
    }
    void run(k[0], k[1]);
    return true;
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    visible: () => o.editable(),
    disabled: () => o.readOnly() || o.editing(),
    canEdit,
    refresh,
    schedule,
    apply,
    run,
    handleKey,
    openCustom,
    closeCustom,
    previewCode,
    async applyCustom(code) {
      const elsewhere = s.customCode !== null && codeSheet !== o.sheetName();
      closeCustom();
      if (elsewhere) return false;
      if (!canEdit()) {
        o.notify("canvas_edit_busy_notice");
        return false;
      }
      return apply({ kind: "style", style: { num_format: code } });
    },
    disarm,
    cellsChanged,
    dispose() {
      if (timer) clearTimeout(timer);
      timer = null;
      disarm();
    },
  };
}
