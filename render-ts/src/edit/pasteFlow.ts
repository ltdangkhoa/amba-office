/**
 * The paste flow of a grid, headless. The paste key (⌘V / Ctrl+V) lets the native `paste`
 * event fire (its clipboard data holds Excel's or Sheets' HTML and the TSV text, without a
 * permission prompt); with ⇧ (and from a menu) it pastes values only. When no `paste` event
 * follows the key within `PASTE_EVENT_MS` (or from a menu), the grid's own copy pastes from
 * memory while nothing else can have changed the clipboard since (`gridCopyIsCurrent`);
 * otherwise the host's `readClipboard` is asked (`readClipboardApi` reads the async Clipboard
 * API).
 *
 * The block lands at the selection's top-left, tiled over a selection that is an exact multiple
 * of it (`planPaste`); the grid's own copy pastes its formulas shifted and its source formats.
 * One owner write (`transport.paste`) through the writer's `send` (version, conflict, busy),
 * one undo step: undo reverts the paste's revision, redo pastes again.
 *
 * Cut: the grid's own copy plus a mark on the source (`markCut`, state `cutMark`). The next
 * paste of that copy in the same file moves the cells to the selection's top-left like Excel's
 * move: the host re-points every reference to them and empties the source in the same write; a
 * refusal (`cut refused [table]`) gets its notice. Esc (`cancelCut`), any other paste (values
 * only too: it pastes the values and ends the cut, as Excel ends a cut on any paste), another
 * copy or another file cancels it.
 *
 * Framework-free: the state (`pasting`, `cutMark`) is plain data replaced on every change and
 * announced through `onChange`; notices, the selection and the clipboard read are callbacks.
 */
import type { CellRect } from "../grid/geometry.js";
import { blockFromClipboard } from "./clipboardParse.js";
import type { EditPreview, EditStep } from "./editHistory.js";
import type { PasteTransport, SpreadsheetCutSource } from "./editTransport.js";
import { gridCopyIsCurrent } from "./gridClipboardOwner.js";
import { currentCopy, MAX_PASTE_CELLS, planPaste, recallCopy, sourceFromCopy, type GridCopy, type PasteSource } from "./pastePlan.js";
import type { SpreadsheetArea, SpreadsheetPasteCell } from "./pasteTypes.js";

/** How long after the paste key the native `paste` event may take before the clipboard is read. */
export const PASTE_EVENT_MS = 150;

/** Clipboard contents: Excel's or Sheets' HTML and the plain text (TSV). */
export interface ClipboardData {
  html: string | null;
  text: string | null;
}

/** The notices of the paste flow; the host translates them. */
export type PasteNoticeKey =
  | "canvas_pasted"
  | "canvas_cut_pasted"
  | "canvas_cut_ready"
  | "canvas_cut_refused_size"
  | "canvas_cut_refused_table"
  | "canvas_cut_refused_array"
  | "canvas_cut_refused_sheet"
  | "canvas_paste_denied"
  | "canvas_paste_empty"
  | "canvas_paste_too_big"
  | "canvas_paste_outside"
  | "canvas_edit_busy_notice";

const CUT_REFUSALS: Record<string, PasteNoticeKey> = {
  size: "canvas_cut_refused_size",
  table: "canvas_cut_refused_table",
  array: "canvas_cut_refused_array",
  sheet: "canvas_cut_refused_sheet",
};

/** The notice of a cut the host refused (`cut refused [table]`), or null. */
export function cutRefusalKey(message: string): PasteNoticeKey | null {
  const m = /cut refused \[(\w+)\]/.exec(message);
  return (m && CUT_REFUSALS[m[1]]) || null;
}

/** The parts of the async Clipboard API the flow reads (`navigator.clipboard` fits). */
export interface ClipboardApi {
  read?: () => Promise<ReadonlyArray<{ types: readonly string[]; getType(type: string): Promise<{ text(): Promise<string> }> }>>;
  readText?: () => Promise<string>;
}

/**
 * Reads HTML and text through the async Clipboard API: `read()` first (HTML and text), else
 * `readText()`; null when there is no clipboard or the read is refused.
 */
export async function readClipboardApi(clip: ClipboardApi | undefined | null): Promise<ClipboardData | null> {
  if (!clip) return null;
  try {
    if (typeof clip.read === "function") {
      let html: string | null = null;
      let text: string | null = null;
      for (const item of await clip.read()) {
        if (!html && item.types.includes("text/html")) html = await (await item.getType("text/html")).text();
        if (!text && item.types.includes("text/plain")) text = await (await item.getType("text/plain")).text();
      }
      if (html || text) return { html, text };
    }
  } catch {
    // read() refused or unsupported: plain text below
  }
  try {
    return { html: null, text: await clip.readText!() };
  } catch {
    return null;
  }
}

/**
 * The writes of one file as the flows use them (an `EditHistory` fits): one owner write sent
 * with the base version (null when refused, handled by the writer), and the undo step.
 */
export interface EditWriter {
  send<T extends { fileVersion: string }>(call: (baseVersion: string) => Promise<T>, shown?: EditPreview, refused?: (message: string) => boolean): Promise<T | null>;
  record(step: EditStep): void;
}

/** The cut source, shown with marching ants until the paste or Esc. */
export interface CutMark {
  sheet: string;
  rect: CellRect;
  /** The grid's own copy the cut made: only a paste of it moves the cells. */
  copy: GridCopy;
}

/** The paste flow's state; a new object after every change. */
export interface PasteFlowState {
  /** A paste is being read, planned or written. */
  readonly pasting: boolean;
  readonly cutMark: CutMark | null;
}

/** A key as the paste flow reads it (a DOM `KeyboardEvent` fits). */
export interface PasteKey {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
}

/** A native `paste` event as the flow reads it (a DOM `ClipboardEvent` fits). */
export interface PasteEventLike {
  /** A paste into a text field (an element inside `textarea, input, [contenteditable]`) is the field's. */
  target?: unknown;
  clipboardData?: { getData(type: string): string } | null;
  preventDefault(): void;
}

export interface PasteFlowOptions {
  transport: PasteTransport;
  writer: EditWriter;
  /** The sheet shown. */
  sheetName: () => string | undefined;
  /** The viewer's language: clipboard numbers are read in it. */
  locale: () => string;
  /** The selection the paste lands on. */
  selection: () => CellRect;
  /** Selects the pasted area (only when its sheet is shown). */
  selectRect: (r: CellRect) => void;
  /** `warn`: the notice is a refusal. */
  notify: (key: PasteNoticeKey, params?: Record<string, string | number>, warn?: boolean) => void;
  /** Whether the grid may paste at all (the file is editable and no cell editor is open). */
  canPaste: () => boolean;
  /** Read-only now (a lock, another writer, a `busy` refusal): a paste gets a notice. */
  readOnly: () => boolean;
  /** A write is saving: a paste is dropped. */
  saving: () => boolean;
  /** Whether the grid's own copy was made in this file (formats then come from its cells, a cut moves). */
  isSameFile: (copy: GridCopy) => boolean;
  /** Reads the system clipboard (the host's permission path); null when refused. */
  readClipboard: () => Promise<ClipboardData | null>;
  /**
   * A block was pasted at `area` of the sheet shown: a runner when it grows an Excel table (the
   * block starts just below or right of one, `tableExpandForBlock`), run after the paste as its
   * own undo step (Excel's auto-expansion); null or absent: nothing.
   */
  tableExpandFor?: (area: CellRect) => (() => unknown) | null;
  /** Timers (default: `setTimeout`, `clearTimeout`). */
  setTimer?: (fn: () => void, ms: number) => unknown;
  clearTimer?: (handle: unknown) => void;
}

export interface PasteFlow {
  state(): PasteFlowState;
  /** Calls `fn` after every state change; returns the unsubscribe. */
  onChange(fn: (s: PasteFlowState) => void): () => void;
  /** Whether the grid may paste now. */
  canPaste(): boolean;
  /** Pastes `data` (or the clipboard) at the selection; `valuesOnly` keeps formats and merges. */
  paste(valuesOnly: boolean, data?: ClipboardData): Promise<void>;
  /**
   * The paste key on the grid: true when it is one here. The host does not prevent the default,
   * so the native `paste` event can follow; without one the clipboard is read.
   */
  handleKey(e: PasteKey): boolean;
  /** The native `paste` event on the grid (not in a text field). */
  onPaste(e: PasteEventLike): void;
  /** Cut: marks `rect` (the grid's own copy of it was just made). */
  markCut(rect: CellRect): void;
  /** Esc: the cut is cancelled (the copy stays on the clipboard); true when there was one. */
  cancelCut(): boolean;
}

function inTextField(target: unknown): boolean {
  const t = target as { closest?: (sel: string) => unknown } | null | undefined;
  return !!t && typeof t.closest === "function" && !!t.closest("textarea, input, [contenteditable]");
}

export function createPasteFlow(o: PasteFlowOptions): PasteFlow {
  const setTimer = o.setTimer ?? ((fn: () => void, ms: number) => setTimeout(fn, ms));
  const clearTimer = o.clearTimer ?? ((h: unknown) => clearTimeout(h as ReturnType<typeof setTimeout>));
  let s: PasteFlowState = { pasting: false, cutMark: null };
  const listeners = new Set<(s: PasteFlowState) => void>();
  let pending: { valuesOnly: boolean; timer: unknown } | null = null;

  function set(patch: Partial<PasteFlowState>) {
    s = { ...s, ...patch };
    for (const fn of [...listeners]) fn(s);
  }

  /** Writes `cells` and records one undo step; true when written. */
  async function write(sheet: string, cells: SpreadsheetPasteCell[], merges: SpreadsheetArea[], valuesOnly: boolean, area: CellRect, cutFrom?: SpreadsheetCutSource) {
    const refused = (message: string) => {
      const key = cutRefusalKey(message);
      if (key) o.notify(key, undefined, true);
      return !!key;
    };
    const send = () => o.writer.send((base) => o.transport.paste(sheet, cells, merges, valuesOnly, base, cutFrom), undefined, refused);
    const res = await send();
    if (!res) return false;
    const select = () => sheet === o.sheetName() && o.selectRect(area);
    select();
    o.notify(cutFrom ? "canvas_cut_pasted" : "canvas_pasted", { count: res.cells });
    let revision = res.revisionId;
    // A block pasted next to a table grows it (Excel's auto-expansion), after the paste's step.
    const expand = sheet === o.sheetName() ? (o.tableExpandFor?.(area) ?? null) : null;
    if (!revision) {
      if (expand) await expand();
      return true;
    }
    o.writer.record({
      sheet,
      cells: [],
      replay: async (side) => {
        if (side === "before") {
          const id = revision;
          const r = id ? await o.writer.send((base) => o.transport.revertOwnerEdit(id, base)) : null;
          if (r) select();
          return !!r;
        }
        const r = await send();
        if (r) {
          revision = r.revisionId;
          select();
        }
        return !!r;
      },
    });
    if (expand) await expand();
    return true;
  }

  async function paste(valuesOnly: boolean, data?: ClipboardData) {
    const sheet = o.sheetName();
    if (!o.canPaste() || !sheet || s.pasting || o.saving()) return;
    if (o.readOnly()) {
      o.notify("canvas_edit_busy_notice", undefined, true);
      return;
    }
    set({ pasting: true });
    try {
      // The grid's own copy, still current (see gridClipboardOwner), pastes from memory: no
      // clipboard read, so a webview shows no native paste prompt.
      const mine = data ? null : gridCopyIsCurrent() ? currentCopy() : null;
      const clip = data ?? (mine ? { html: null, text: mine.text } : await o.readClipboard());
      if (!clip) {
        o.notify("canvas_paste_denied", undefined, true);
        return;
      }
      const own = recallCopy(clip.text);
      const sameFile = !!own && o.isSameFile(own);
      // A cut moves only when its own copy is still on the clipboard and the file is the same.
      // Any other paste ends the cut, values only included (Excel ends a cut on every paste).
      const mark = s.cutMark;
      const cut = !valuesOnly && own && sameFile && mark?.copy === own ? mark : null;
      if (mark && !cut) set({ cutMark: null });
      const found: PasteSource | null = own
        ? sourceFromCopy(own, sameFile, valuesOnly)
        : (() => {
            const block = blockFromClipboard(clip.html, clip.text, o.locale());
            return block ? { block } : null;
          })();
      if (!found || !found.block.rows || !found.block.cols) {
        o.notify("canvas_paste_empty", undefined, true);
        return;
      }
      // Moved formulas keep their text: no source cell to shift from.
      const src: PasteSource = cut ? { block: found.block, ...(found.styleFrom ? { styleFrom: found.styleFrom } : {}) } : found;
      // A cut lands once at the selection's top-left (Excel does not tile a move).
      const sel = o.selection();
      const plan = planPaste(src, cut ? { firstRow: sel.firstRow, firstCol: sel.firstCol, lastRow: sel.firstRow, lastCol: sel.firstCol } : sel, valuesOnly);
      if (plan.kind === "tooBig") {
        o.notify("canvas_paste_too_big", { count: plan.cells, max: MAX_PASTE_CELLS }, true);
        return;
      }
      if (plan.kind === "outside") {
        o.notify("canvas_paste_outside", undefined, true);
        return;
      }
      const a = plan.area;
      const cutFrom = cut ? { sheet: cut.sheet, ...cut.rect } : undefined;
      const done = await write(sheet, plan.cells, plan.merges, valuesOnly, { firstRow: a.firstRow, firstCol: a.firstCol, lastRow: a.lastRow, lastCol: a.lastCol }, cutFrom);
      if (cut && done) set({ cutMark: null });
    } finally {
      set({ pasting: false });
    }
  }

  function markCut(rect: CellRect) {
    const sheet = o.sheetName();
    const copy = currentCopy();
    if (!sheet || !copy || !o.canPaste() || o.readOnly()) return;
    set({ cutMark: { sheet, rect: { ...rect }, copy } });
    o.notify("canvas_cut_ready");
  }

  function cancelCut(): boolean {
    if (!s.cutMark) return false;
    set({ cutMark: null });
    return true;
  }

  function handleKey(e: PasteKey): boolean {
    const mod = e.ctrlKey || e.metaKey;
    if (!mod || e.altKey || e.key.toLowerCase() !== "v" || !o.canPaste()) return false;
    if (pending) clearTimer(pending.timer);
    const valuesOnly = e.shiftKey;
    pending = {
      valuesOnly,
      timer: setTimer(() => {
        pending = null;
        void paste(valuesOnly);
      }, PASTE_EVENT_MS),
    };
    return true;
  }

  function onPaste(e: PasteEventLike) {
    if (inTextField(e.target)) return;
    if (!o.canPaste()) return;
    e.preventDefault();
    const valuesOnly = pending?.valuesOnly ?? false;
    if (pending) clearTimer(pending.timer);
    pending = null;
    const d = e.clipboardData;
    void paste(valuesOnly, { html: d?.getData("text/html") || null, text: d?.getData("text/plain") || null });
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    canPaste: () => o.canPaste(),
    paste,
    handleKey,
    onPaste,
    markCut,
    cancelCut,
  };
}
