/**
 * The workbook tidy of a spreadsheet grid, headless:
 *
 * - offered only when the open workbook is bloated (`transport.tidyInfo`: many empty formatted
 *   cells outside the data, or many named styles) and the file may be edited; `refresh` reads
 *   that again, and only the newest answer counts;
 * - run only after the owner confirms the dialog (`ask`, then `confirm` or `cancel`), as one
 *   owner edit through the host's writer (busy refusal, version check, revision) with one undo
 *   step: undo reverts the revision, redo tidies again with the same choice;
 * - the dialog shows the two kinds of removable cells: those formatted like their row or column
 *   (always removed) and those with a format of their own that draws nothing (removed only when
 *   `includeOwn`; on by default from `OWN_FORMAT_DEFAULT_ON` of them);
 * - while it runs, the host's phase (`progress`, fed by the host from its own progress events)
 *   and the elapsed seconds are state.
 *
 * Only `.xlsx` and `.xlsm` files are tidied. Framework-free: plain state announced through
 * `onChange`; notices are keys for the host to translate.
 */
import type { SpreadsheetTidyInfo, TidyTransport } from "./editTransport.js";
import { groupedNumberText, numbersOf, type OfficeLocale } from "./numberLocale.js";
import type { EditWriter } from "./pasteFlow.js";
import { placeHolds, writePlace, type WritePlace } from "./writePlace.js";

/** The host's tidy phases, in order. */
export const TIDY_PHASES = ["scanning", "removing", "verifying", "writing"] as const;
export type TidyPhase = (typeof TIDY_PHASES)[number];

/** A progress event of the host's tidy. */
export interface TidyProgress {
  /** The project of `filePath`, when the host has several; a window of another one ignores the event. */
  projectId?: string;
  filePath: string;
  phase: TidyPhase;
}

/** Own-format cells ticked for removal by default from this many on. */
export const OWN_FORMAT_DEFAULT_ON = 100_000;

/** A byte size as the done notice shows it, with the `decimal` sign of the person: `1.5 MB`, or whole KB (at least 1). */
export const tidyBytes = (n: number, decimal = "."): string => (n >= 1024 * 1024 ? `${(n / 1024 / 1024).toFixed(1).replace(".", decimal)} MB` : `${Math.max(1, Math.round(n / 1024))} KB`);

/** Whether a file of this name can be tidied (`.xlsx`, `.xlsm`). */
export function tidyFormat(fileName: string): boolean {
  return /\.(xlsx|xlsm)$/i.test(fileName);
}

/** The done notice's key; it takes `{ cells, styles, before, after }`. */
export type TidyNoticeKey = "canvas_tidy_done" | "canvas_edit_conflict";

/** The counts the dialog and the menu tip show, as locale strings (a type literal, so it is a translation's params record). */
export type TidyCounts = {
  cells: string;
  same: string;
  own: string;
  styles: string;
};

export interface WorkbookTidyState {
  readonly info: SpreadsheetTidyInfo | null;
  /** The confirm dialog is open. */
  readonly confirming: boolean;
  /** Remove the empty cells with a format of their own too (the dialog's checkbox). */
  readonly includeOwn: boolean;
  readonly running: boolean;
  /** The host's current phase while running. */
  readonly phase: TidyPhase | null;
  /** Whole seconds since the run started. */
  readonly elapsed: number;
}

/** The clock of the elapsed seconds (tests pass their own). */
export interface TidyClock {
  now(): number;
  /** Calls `fn` every `ms`; returns the stop. */
  every(ms: number, fn: () => void): () => void;
}

const systemClock: TidyClock = {
  now: () => Date.now(),
  every(ms, fn) {
    const id = setInterval(fn, ms);
    return () => clearInterval(id);
  },
};

export interface WorkbookTidyOptions {
  transport: TidyTransport;
  writer: EditWriter;
  /** Whether the host can reach the file now. */
  hasFile: () => boolean;
  /** The file's name or path: its extension says whether it can be tidied. */
  fileName: () => string;
  sheetName: () => string | undefined;
  /** What the file is now (`WritePlaceOptions.fileMark`): a change refuses a write that waited. */
  fileMark?: () => string;
  editable: () => boolean;
  readOnly: () => boolean;
  notify: (key: TidyNoticeKey, params?: Record<string, string | number>, warn?: boolean) => void;
  clock?: TidyClock;
  /** How a person writes numbers; without it the counts have the signs of the browser, and sizes a point. */
  locale?: () => OfficeLocale;
}

export interface WorkbookTidy {
  state(): WorkbookTidyState;
  /** Calls `fn` after every change; returns the unsubscribe. */
  onChange(fn: (s: WorkbookTidyState) => void): () => void;
  /** Reads the bloat again (a new file, or after a tidy or its undo). */
  refresh(): Promise<void>;
  /** The tidy is offered: the workbook is bloated and may be edited. */
  offered(): boolean;
  counts(): TidyCounts;
  /** Opens the confirm dialog (not while read-only or running). */
  ask(): void;
  setIncludeOwn(on: boolean): void;
  /** Closes the dialog and tidies. */
  confirm(): Promise<void>;
  cancel(): void;
  /** The host's progress for this file: shown only while running. */
  progress(phase: TidyPhase): void;
  /** Stops the clock (the host's view goes away). */
  dispose(): void;
}

export function createWorkbookTidy(o: WorkbookTidyOptions): WorkbookTidy {
  const clock = o.clock ?? systemClock;
  let s: WorkbookTidyState = { info: null, confirming: false, includeOwn: false, running: false, phase: null, elapsed: 0 };
  const listeners = new Set<(s: WorkbookTidyState) => void>();
  function set(p: Partial<WorkbookTidyState>) {
    s = { ...s, ...p };
    for (const fn of listeners) fn(s);
  }
  let stop: (() => void) | null = null;
  let asked = 0;
  /** When the open dialog was asked for. */
  let askedAt: WritePlace | undefined;

  async function refresh() {
    const mine = ++asked;
    if (!o.hasFile() || !tidyFormat(o.fileName())) {
      set({ info: null });
      return;
    }
    try {
      const i = await o.transport.tidyInfo();
      if (mine === asked) set({ info: i });
    } catch {
      if (mine === asked) set({ info: null });
    }
  }

  const offered = () => !!s.info?.bloated && o.editable();
  const n = (v: number | undefined) => (o.locale ? groupedNumberText(v ?? 0, o.locale()) : (v ?? 0).toLocaleString());
  const size = (bytes: number) => tidyBytes(bytes, o.locale && numbersOf(o.locale()).decimal);

  function startClock() {
    const t0 = clock.now();
    set({ elapsed: 0, phase: "scanning" });
    stop = clock.every(250, () => set({ elapsed: Math.floor((clock.now() - t0) / 1000) }));
  }

  function stopClock() {
    stop?.();
    stop = null;
  }

  /** One tidy through the writer, with the progress shown. */
  async function clean(own: boolean) {
    set({ running: true });
    startClock();
    try {
      return await o.writer.send((base) => o.transport.tidy(base, own));
    } finally {
      stopClock();
      set({ running: false, phase: null });
    }
  }

  async function confirm() {
    set({ confirming: false });
    if (askedAt && !placeHolds(o, askedAt)) return o.notify("canvas_edit_conflict", undefined, true);
    const sheet = askedAt?.sheet ?? o.sheetName() ?? "";
    const own = s.includeOwn;
    const res = await clean(own);
    if (!res) return;
    let revision = res.revisionId;
    o.writer.record({
      sheet,
      cells: [],
      wide: true,
      replay: async (side) => {
        if (side === "before") {
          const id = revision;
          const ok = !!(await o.writer.send((base) => o.transport.revertOwnerEdit(id, base)));
          void refresh();
          return ok;
        }
        const again = await clean(own);
        if (again) revision = again.revisionId;
        void refresh();
        return !!again;
      },
    });
    o.notify("canvas_tidy_done", { cells: n(res.removedCells), styles: n(res.removedStyles), before: size(res.bytesBefore), after: size(res.bytesAfter) });
    void refresh();
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    refresh,
    offered,
    counts: () => ({ cells: n(s.info?.removableCells), same: n(s.info?.sameFormatCells), own: n(s.info?.ownFormatCells), styles: n(s.info?.unusedNamedStyles) }),
    ask() {
      if (!offered() || o.readOnly() || s.running) return;
      askedAt = writePlace(o);
      set({ includeOwn: (s.info?.ownFormatCells ?? 0) > OWN_FORMAT_DEFAULT_ON, confirming: true });
    },
    setIncludeOwn: (on) => set({ includeOwn: on }),
    confirm,
    cancel: () => set({ confirming: false }),
    progress(phase) {
      if (s.running) set({ phase });
    },
    dispose: stopClock,
  };
}
