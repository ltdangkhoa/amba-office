/**
 * What a host supplies to `useSheetGrid` and `useSheetZoom`: the reads of the shown file, its
 * fonts and, for measuring only, timing and memory hooks. The controller keeps no file name,
 * no transport and no storage of its own.
 */
import type { GridPerfSink, PerfLayout, SheetDrawingsJson, SheetLayoutJson, Tile, TileRequest, OfficeLocale } from "amba-office-render";

/** A sheet's layout with the sheet it is of; `fileVersion` names the file version it was read from. */
export type SheetLayoutData = SheetLayoutJson & { sheetIndex: number; fileVersion?: string };

/** One file, bound when asked for. A late answer still belongs to that file. */
export interface SheetSource {
  layout(sheet: string | null): Promise<SheetLayoutData>;
  /**
   * The cells of a block. `version` is the layout's `fileVersion`: when the file is another one by
   * now, the answer is its cells all the same, marked with `TILE_FLAG_OTHER_VERSION` (the crate's
   * `mark_other_version`). The grid then reads the layout again. A host that ignores the version may
   * have a typed text placed by the cells of a newer file in the rows of an older one.
   */
  tile(sheet: string | null, r: TileRequest, locale: OfficeLocale, version?: string): Promise<ArrayBuffer | Uint8Array>;
  drawings(sheet: string | null, locale: OfficeLocale): Promise<SheetDrawingsJson>;
}

/**
 * The whole read of a sheet whose first layout covered its head only (`complete: false`). For a sheet
 * that is whole: its cells have other marks now, in the same version, and are loaded again.
 */
export interface SheetComplete {
  sheetIndex: number;
  /** The file version of the layout this completes. */
  fileVersion: string;
  /** The exact layout; null when the whole read failed (`error`). */
  layout: SheetLayoutData | null;
  error: string | null;
}

export interface SheetGridPort {
  /** Opaque. Changes when another file is shown, also while `source()` is null. */
  fileKey(): string;
  /** The file shown now, or null when there is none to read. */
  source(): SheetSource | null;
  /** Whole-sheet reads of the file shown when the event arrives; other files are filtered out by the host. */
  onSheetComplete(cb: (e: SheetComplete) => void): Promise<() => void>;
  fonts: {
    /** Loads the faces a first paint should wait for (briefly). Never rejects. */
    preload(): Promise<void>;
    /** Calls `cb` when faces asked for by `request` have loaded; returns the stop function. */
    onLoaded(cb: () => void): () => void;
    /** Starts loading the faces of a CSS font. */
    request(cssFont: string): void;
  };
  /** Development only; absent in production. */
  perf?: { sink(): GridPerfSink | null; layout(l: PerfLayout): void };
  /** Counts of live objects. */
  live?: { layout(l: SheetLayoutData): void; tile(t: Tile): void };
  /** Memory readout of the shown tiles, in bytes. Returns the stop function. */
  memory?(read: () => number): () => void;
}

/** Where the zoom a user chose for a file is kept (1 = 100 %). */
export interface SheetZoomStore {
  /** Changes with the file; the choice is then read again. */
  key(): string;
  load(): number | null;
  save(zoom: number): void;
}
