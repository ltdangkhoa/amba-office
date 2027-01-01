/*
 * A host may keep its own copy of this module; keep both in step.
 */
/**
 * Decoder of the binary spreadsheet tile. The format is specified in the crate's
 * `src/xlsx/tile_codec.rs`; this mirrors its version 1.
 * Little-endian, no alignment; colours are `0xRRGGBBAA` with 0 = automatic / none.
 */

export const TILE_MAGIC = "AMBT";
export const TILE_VERSION = 1;

export const TILE_FLAG_DATE1904 = 1;
export const TILE_FLAG_GRIDLINES = 2;
export const TILE_FLAG_FROZEN = 4;
/** The cells are of another file version than the one they were asked for. */
export const TILE_FLAG_OTHER_VERSION = 8;

export const CELL_ALIGN_MASK = 0b11;
export const CELL_FORMULA = 1 << 2;
export const CELL_CF = 1 << 3;
export const CELL_COLOR = 1 << 4;
export const CELL_TRUE = 1 << 5;
/** The same bit in a text cell: the text reads as a number (`isNumberText`). */
export const CELL_NUMBER_TEXT = CELL_TRUE;
/** A `*x` fill of the number format. */
export const CELL_FILL = 1 << 6;
/** The editor text of a number follows. */
export const CELL_EDIT = 1 << 7;

/** Bit of a row in section 7: the value the cell shows may be out of date. */
export const COMPUTED_OUTDATED = 0x80000000;

export const H_ALIGN = ["general", "left", "center", "right", "fill", "justify", "centerContinuous", "distributed"] as const;
export const V_ALIGN = ["top", "center", "bottom", "justify", "distributed"] as const;
export const BORDER_STYLES = [
  "none", "thin", "medium", "dashed", "dotted", "thick", "double", "hair",
  "mediumDashed", "dashDot", "mediumDashDot", "dashDotDot", "mediumDashDotDot", "slantDashDot",
] as const;
export const UNDERLINES = ["none", "single", "double", "singleAccounting", "doubleAccounting"] as const;

/** Pattern names by tile code (section 8; 0 none and 1 solid never travel). */
export const PATTERNS = [
  "none", "solid", "mediumGray", "darkGray", "lightGray", "darkHorizontal", "darkVertical", "darkDown",
  "darkUp", "darkGrid", "darkTrellis", "lightHorizontal", "lightVertical", "lightDown", "lightUp",
  "lightGrid", "lightTrellis", "gray125", "gray0625",
] as const;

/** A pattern fill: `fg` dots or lines over `bg` (tile section 8). */
export interface TilePattern {
  name: (typeof PATTERNS)[number];
  fg: number;
  bg: number;
}

/** A conditional-format graphic drawn in a cell (tile section 9). */
export type TileGraphic =
  | { kind: "dataBar"; start: number; end: number; color: number }
  | { kind: "icon"; set: number; index: number };

/** The value a formula cell shows (tile section 7); a cell that shows the file's own has none. */
export interface TileComputed {
  /**
   * Why the crate could not compute a value the file does not store (`#AMBA?`). Null when it did, and
   * when `outdated`.
   */
  note: string | null;
  /**
   * The value shown may be out of date: it is the one saved in the file, not calculated here, or was
   * computed from such a value.
   */
  outdated?: true;
}

/** A blank as wide as `ch` at the placeholder space `at` (UTF-16 index) of a cell's text. */
export interface TilePad {
  at: number;
  ch: string;
}

export interface TileEdge {
  style: (typeof BORDER_STYLES)[number];
  /** `0xRRGGBBAA`, or null for automatic. */
  color: number | null;
}

export interface TileStyle {
  fontName: string;
  fontSize: number;
  bold: boolean;
  italic: boolean;
  strike: boolean;
  underline: (typeof UNDERLINES)[number];
  vertAlign: "baseline" | "superscript" | "subscript";
  hAlign: (typeof H_ALIGN)[number];
  vAlign: (typeof V_ALIGN)[number];
  wrap: boolean;
  shrink: boolean;
  indent: number;
  /** The number format is `General`: numbers are shortened to the cell width. */
  general: boolean;
  rotation: number;
  fontColor: number | null;
  fill: number | null;
  /** A pattern fill; `fill` is then its one-colour approximation. */
  pattern?: TilePattern | null;
  /** Top, right, bottom, left. */
  borders: [TileEdge, TileEdge, TileEdge, TileEdge];
}

export type TileValue =
  | { kind: "empty" }
  | { kind: "number"; value: number }
  | { kind: "text"; value: string }
  | { kind: "bool"; value: boolean }
  | { kind: "error"; value: string };

/** Whether the cell holds a number that is stored as text, which a formula leaves out of a sum. */
export const isNumberText = (cell: Pick<TileCell, "value" | "flags">): boolean => cell.value.kind === "text" && (cell.flags & CELL_NUMBER_TEXT) !== 0;

export interface TileCell {
  /** Sheet coordinates, 0-based. */
  row: number;
  col: number;
  flags: number;
  style: number;
  value: TileValue;
  /** Display text (number format applied); null for empty cells. */
  text: string | null;
  formula: string | null;
  color: number | null;
  /** Alignment under `general`. */
  align: "left" | "right" | "center";
  /** `*x` fill: the character repeated at `at` (UTF-16 index into `text`) to fill the cell. */
  fill: { at: number; ch: string } | null;
  /**
   * Blanks of `_x` and `?` (tile section 10), in text order: `text` holds a U+0020 at each
   * `at` (UTF-16 index) that is laid out as wide as `ch` and draws nothing. Absent: none.
   */
  pads?: TilePad[];
  /**
   * What the editor shows for a number instead of the raw value: a date in the locale's short
   * date, `12.5%`; in Vietnamese `12.3450` for 12.345. The plain digits: a text cell (`@`), where what is
   * typed stays text. Absent or null: the raw number.
   */
  edit?: string | null;
  /** What the crate knows about the value this formula shows (tile section 7). */
  amba?: TileComputed;
  /** A data bar or icon of a conditional format (tile section 9); the icon when the cell has both. */
  graphic?: TileGraphic;
  /** The data bar under the icon of `graphic`. */
  bar?: TileGraphic;
}

export interface TileMerge {
  firstRow: number;
  firstCol: number;
  lastRow: number;
  lastCol: number;
}

export interface Tile {
  version: number;
  flags: number;
  sheet: number;
  row0: number;
  col0: number;
  rowCount: number;
  colCount: number;
  frozenRows: number;
  frozenCols: number;
  defaultRowHeight: number;
  defaultColWidth: number;
  styles: TileStyle[];
  cells: TileCell[];
  merges: TileMerge[];
  /** Points, per row of the tile. */
  rowHeights: Float32Array;
  hiddenRows: boolean[];
  /** Characters, per column of the tile. */
  colWidths: Float32Array;
  hiddenCols: boolean[];
}

const ALIGN = ["left", "right", "center", "left"] as const;
const utf8 = new TextDecoder("utf-8", { fatal: true });

/** The sheet row of a section 7 entry, and what the entry says about the cell. */
const rowOfComputed = (r: number) => (r >= COMPUTED_OUTDATED ? r - COMPUTED_OUTDATED : r);
const computedOf = (r: number, note: string | null | undefined): TileComputed =>
  r >= COMPUTED_OUTDATED ? { note: null, outdated: true } : { note: note || null };

/** `0xRRGGBBAA` → `#RRGGBB` (or `#RRGGBBAA` when not opaque). */
export function rgbaToCss(c: number): string {
  const v = c >>> 0;
  return (v & 0xff) === 0xff ? `#${(v >>> 8).toString(16).padStart(6, "0").toUpperCase()}` : `#${v.toString(16).padStart(8, "0").toUpperCase()}`;
}

export function decodeTile(input: ArrayBuffer | Uint8Array): Tile {
  // `isView`, not `instanceof`: buffers may come from another realm (tests, workers).
  const bytes = ArrayBuffer.isView(input) ? new Uint8Array(input.buffer, input.byteOffset, input.byteLength) : new Uint8Array(input);
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let at = 0;
  const need = (n: number) => {
    if (at + n > bytes.byteLength) throw new Error(`tile truncated at byte ${at}`);
  };
  const u8 = () => (need(1), dv.getUint8(at++));
  const u16 = () => (need(2), (at += 2), dv.getUint16(at - 2, true));
  const u32 = () => (need(4), (at += 4), dv.getUint32(at - 4, true));
  const f32 = () => (need(4), (at += 4), dv.getFloat32(at - 4, true));
  const f64 = () => (need(8), (at += 8), dv.getFloat64(at - 8, true));
  const color = () => {
    const v = u32();
    return v === 0 ? null : v;
  };

  need(4);
  const magic = String.fromCharCode(bytes[0], bytes[1], bytes[2], bytes[3]);
  at = 4;
  if (magic !== TILE_MAGIC) throw new Error("not a tile (bad magic)");
  const version = u16();
  if (version !== TILE_VERSION) throw new Error(`unsupported tile version ${version}`);
  const flags = u16();
  const sheet = u32();
  const row0 = u32();
  const col0 = u32();
  const rowCount = u32();
  const colCount = u32();
  const frozenRows = u32();
  const frozenCols = u32();
  const defaultRowHeight = f32();
  const defaultColWidth = f32();

  const nStrings = u32();
  const strings: string[] = new Array(nStrings);
  for (let i = 0; i < nStrings; i++) {
    const len = u32();
    need(len);
    strings[i] = utf8.decode(bytes.subarray(at, at + len));
    at += len;
  }
  const str = (i: number) => {
    const s = strings[i];
    if (s === undefined) throw new Error(`bad string index ${i}`);
    return s;
  };

  const nStyles = u32();
  const styles: TileStyle[] = new Array(nStyles);
  for (let i = 0; i < nStyles; i++) {
    const fontName = str(u32());
    const fontSize = f32();
    const ff = u8();
    const h = u8();
    const v = u8();
    const af = u8();
    const indent = u8();
    const numFlags = u8();
    const rotation = u16();
    const fontColor = color();
    const fill = color();
    const borders = [0, 1, 2, 3].map(() => {
      const code = u8();
      const style = BORDER_STYLES[code];
      if (!style) throw new Error(`bad border style ${code}`);
      return { style, color: color() };
    }) as TileStyle["borders"];
    styles[i] = {
      fontName,
      fontSize,
      bold: (ff & 1) !== 0,
      italic: (ff & 2) !== 0,
      strike: (ff & 4) !== 0,
      underline: UNDERLINES[(ff >> 3) & 7] ?? "none",
      vertAlign: (["baseline", "superscript", "subscript"] as const)[(ff >> 6) & 3] ?? "baseline",
      hAlign: H_ALIGN[h] ?? "general",
      vAlign: V_ALIGN[v] ?? "bottom",
      wrap: (af & 1) !== 0,
      shrink: (af & 2) !== 0,
      indent,
      general: (numFlags & 1) !== 0,
      rotation,
      fontColor,
      fill,
      borders,
    };
  }

  const nCells = u32();
  const cells: TileCell[] = new Array(nCells);
  let row = row0;
  for (let i = 0; i < nCells; i++) {
    row += u16();
    const col = col0 + u16();
    const kind = u8();
    const cf = u8();
    const style = u16();
    let value: TileValue;
    switch (kind) {
      case 0: value = { kind: "empty" }; break;
      case 1: value = { kind: "number", value: f64() }; break;
      case 2: value = { kind: "text", value: str(u32()) }; break;
      case 3: value = { kind: "bool", value: (cf & CELL_TRUE) !== 0 }; break;
      case 4: value = { kind: "error", value: str(u32()) }; break;
      default: throw new Error(`bad cell kind ${kind}`);
    }
    const text = kind === 0 ? null : str(u32());
    const formula = cf & CELL_FORMULA ? str(u32()) : null;
    const c = cf & CELL_COLOR ? color() : null;
    const fill = cf & CELL_FILL ? { at: u32(), ch: String.fromCodePoint(u32()) } : null;
    const edit = cf & CELL_EDIT ? str(u32()) : null;
    cells[i] = { row, col, flags: cf, style, value, text, formula, color: c, align: ALIGN[cf & CELL_ALIGN_MASK], fill, edit };
  }

  const nMerges = u32();
  const merges: TileMerge[] = new Array(nMerges);
  for (let i = 0; i < nMerges; i++) {
    merges[i] = { firstRow: u32(), firstCol: u32(), lastRow: u32(), lastCol: u32() };
  }
  const rowHeights = new Float32Array(rowCount);
  for (let i = 0; i < rowCount; i++) rowHeights[i] = f32();
  const bits = (n: number) => {
    const len = Math.ceil(n / 8);
    need(len);
    const out = new Array<boolean>(n);
    for (let i = 0; i < n; i++) out[i] = (bytes[at + (i >> 3)] & (1 << (i & 7))) !== 0;
    at += len;
    return out;
  };
  const hiddenRows = bits(rowCount);
  const colWidths = new Float32Array(colCount);
  for (let i = 0; i < colCount; i++) colWidths[i] = f32();
  const hiddenCols = bits(colCount);
  // Section 7 (optional): formula cells whose value the crate computed, or may be out of date.
  const byPos = new Map<number, TileCell>();
  if (at < bytes.byteLength) {
    for (const c of cells) byPos.set((c.row - row0) * colCount + (c.col - col0), c);
    const n = u32();
    for (let i = 0; i < n; i++) {
      const r = u32();
      const c = u32();
      const note = str(u32());
      const cell = byPos.get((rowOfComputed(r) - row0) * colCount + (c - col0));
      if (cell) cell.amba = computedOf(r, note);
    }
  }
  // Sections 8 and 9 (optional; present when section 10 is): pattern fills by style, cell graphics.
  if (at < bytes.byteLength) {
    const nPatterns = u32();
    for (let i = 0; i < nPatterns; i++) {
      const style = u16();
      const code = u8();
      const name = PATTERNS[code];
      if (!name) throw new Error(`bad pattern ${code}`);
      const fg = u32();
      const bg = u32();
      if (styles[style]) styles[style].pattern = { name, fg, bg };
    }
    const nGraphics = u32();
    for (let i = 0; i < nGraphics; i++) {
      const r = u32();
      const c = u32();
      const kind = u8();
      let graphic: TileGraphic;
      if (kind === 1) graphic = { kind: "dataBar", start: f32(), end: f32(), color: u32() };
      else if (kind === 2) {
        graphic = { kind: "icon", set: u32(), index: u32() };
        u32();
      } else throw new Error(`bad cell graphic kind ${kind}`);
      const cell = byPos.get((r - row0) * colCount + (c - col0));
      if (cell) addGraphic(cell, graphic);
    }
  }
  // Section 10 (optional): blanks of `_x` and `?` in display texts.
  if (at < bytes.byteLength) {
    const n = u32();
    for (let i = 0; i < n; i++) {
      const r = u32();
      const c = u32();
      const k = u8();
      const pads: TilePad[] = new Array(k);
      for (let j = 0; j < k; j++) pads[j] = { at: u32(), ch: String.fromCodePoint(u32()) };
      const cell = byPos.get((r - row0) * colCount + (c - col0));
      if (cell && k > 0) cell.pads = pads;
    }
  }
  if (at !== bytes.byteLength) throw new Error(`${bytes.byteLength - at} trailing bytes`);

  return {
    version, flags, sheet, row0, col0, rowCount, colCount, frozenRows, frozenCols,
    defaultRowHeight, defaultColWidth, styles, cells, merges, rowHeights, hiddenRows, colWidths, hiddenCols,
  };
}

// ─── Struct-of-arrays decode ───

/** What sections 7, 9 and 10 add to one cell of a {@link TileSoA} (sparse). */
export interface TileCellExtra {
  amba?: TileComputed;
  graphic?: TileGraphic;
  bar?: TileGraphic;
  pads?: TilePad[];
}

/** Gives a cell a graphic of section 9. Of two entries the bar lies under the icon. */
function addGraphic(cell: Pick<TileCellExtra, "graphic" | "bar">, graphic: TileGraphic): void {
  if (cell.graphic?.kind === "dataBar" && graphic.kind === "icon") cell.bar = cell.graphic;
  cell.graphic = graphic;
}

/**
 * The plain data of a {@link TileSoA}: numbers, strings, plain objects and typed arrays only,
 * so it survives `postMessage`; {@link tileSoATransfer} lists its buffers. Cell `i` is the
 * `i`-th entry of every per-cell array, in the order of `Tile.cells` (row-major).
 */
export interface TileSoAData {
  version: number;
  flags: number;
  sheet: number;
  row0: number;
  col0: number;
  rowCount: number;
  colCount: number;
  frozenRows: number;
  frozenCols: number;
  defaultRowHeight: number;
  defaultColWidth: number;
  /**
   * The tile's string table, packed: string `k` is the UTF-8 of `stringBytes` from
   * `stringEnd[k - 1]` (0 for the first) to `stringEnd[k]`, decoded on first use. Per-cell
   * string fields are indexes into it, -1 = null. Packed so a worker's answer is moved, not
   * copied string by string.
   */
  stringBytes: Uint8Array;
  stringEnd: Uint32Array;
  styles: TileStyle[];
  merges: TileMerge[];
  rowHeights: Float32Array;
  /** 1 = hidden, per row of the tile. */
  hiddenRows: Uint8Array;
  colWidths: Float32Array;
  hiddenCols: Uint8Array;
  cellCount: number;
  /** Sheet coordinates, 0-based. */
  cellRow: Uint32Array;
  cellCol: Uint32Array;
  cellStyle: Uint16Array;
  /** 0 empty, 1 number, 2 text, 3 bool, 4 error (the tile's own codes). */
  cellKind: Uint8Array;
  /** `TileCell.flags`. */
  cellFlags: Uint8Array;
  /** The value of a number cell; 0 otherwise. */
  cellNumber: Float64Array;
  /** String of a text or error value. */
  cellValue: Int32Array;
  cellText: Int32Array;
  cellFormula: Int32Array;
  cellEdit: Int32Array;
  /** `0xRRGGBBAA`; 0 = null. */
  cellColor: Uint32Array;
  /** `*x` fill (flag `CELL_FILL`): UTF-16 index and the code point repeated. */
  cellFillAt: Uint32Array;
  cellFillCh: Uint32Array;
  /** Sections 7, 9 and 10, by cell index, ascending. */
  extras: Array<[number, TileCellExtra]>;
}

/** The buffers of a {@link TileSoAData} to hand to `postMessage` as transferables. */
export function tileSoATransfer(d: TileSoAData): ArrayBuffer[] {
  const arrays = [
    d.stringBytes, d.stringEnd, d.rowHeights, d.hiddenRows, d.colWidths, d.hiddenCols, d.cellRow, d.cellCol, d.cellStyle, d.cellKind,
    d.cellFlags, d.cellNumber, d.cellValue, d.cellText, d.cellFormula, d.cellEdit, d.cellColor, d.cellFillAt, d.cellFillCh,
  ];
  const out = new Set<ArrayBuffer>();
  for (const a of arrays) if (a.buffer instanceof ArrayBuffer && a.buffer.byteLength > 0) out.add(a.buffer);
  return [...out];
}

/**
 * A decoded tile as struct-of-arrays ({@link decodeTileSoA}): typed arrays per cell field and
 * a string table, with `cell(i)` building the {@link TileCell} of `decodeTile` lazily (and
 * keeping it). Header fields, `styles` and `merges` are those of `decodeTile`.
 */
export class TileSoA {
  readonly data: TileSoAData;
  readonly version: number;
  readonly flags: number;
  readonly sheet: number;
  readonly row0: number;
  readonly col0: number;
  readonly rowCount: number;
  readonly colCount: number;
  readonly frozenRows: number;
  readonly frozenCols: number;
  readonly defaultRowHeight: number;
  readonly defaultColWidth: number;
  readonly styles: TileStyle[];
  readonly merges: TileMerge[];
  readonly cellCount: number;
  private readonly views: Array<TileCell | undefined>;
  private readonly strs: Array<string | undefined>;
  private extra: Map<number, TileCellExtra> | null = null;

  /** Wraps data from {@link decodeTileSoA} or received from a worker (no copy). */
  constructor(data: TileSoAData) {
    this.data = data;
    this.version = data.version;
    this.flags = data.flags;
    this.sheet = data.sheet;
    this.row0 = data.row0;
    this.col0 = data.col0;
    this.rowCount = data.rowCount;
    this.colCount = data.colCount;
    this.frozenRows = data.frozenRows;
    this.frozenCols = data.frozenCols;
    this.defaultRowHeight = data.defaultRowHeight;
    this.defaultColWidth = data.defaultColWidth;
    this.styles = data.styles;
    this.merges = data.merges;
    this.cellCount = data.cellCount;
    this.views = new Array(data.cellCount);
    this.strs = new Array(data.stringEnd.length);
  }

  /** String `k` of the table, decoded on first use. */
  string(k: number): string {
    let v = this.strs[k];
    if (v === undefined) {
      const d = this.data;
      v = utf8.decode(d.stringBytes.subarray(k === 0 ? 0 : d.stringEnd[k - 1], d.stringEnd[k]));
      this.strs[k] = v;
    }
    return v;
  }

  /** Sheet row of cell `i`. */
  row(i: number): number {
    return this.data.cellRow[i];
  }

  /** Sheet column of cell `i`. */
  col(i: number): number {
    return this.data.cellCol[i];
  }

  /** Display text of cell `i`; null for empty cells. No cell object is built. */
  text(i: number): string | null {
    const s = this.data.cellText[i];
    return s < 0 ? null : this.string(s);
  }

  /** Cell `i` as `decodeTile` gives it, built on first use. */
  cell(i: number): TileCell {
    const v = this.views[i];
    if (v) return v;
    const d = this.data;
    const kind = d.cellKind[i];
    const cf = d.cellFlags[i];
    let value: TileValue;
    switch (kind) {
      case 0: value = { kind: "empty" }; break;
      case 1: value = { kind: "number", value: d.cellNumber[i] }; break;
      case 2: value = { kind: "text", value: this.string(d.cellValue[i]) }; break;
      case 3: value = { kind: "bool", value: (cf & CELL_TRUE) !== 0 }; break;
      default: value = { kind: "error", value: this.string(d.cellValue[i]) }; break;
    }
    const str = (k: number) => (k < 0 ? null : this.string(k));
    const color = d.cellColor[i];
    const cell: TileCell = {
      row: d.cellRow[i],
      col: d.cellCol[i],
      flags: cf,
      style: d.cellStyle[i],
      value,
      text: str(d.cellText[i]),
      formula: str(d.cellFormula[i]),
      color: color === 0 ? null : color,
      align: ALIGN[cf & CELL_ALIGN_MASK],
      fill: cf & CELL_FILL ? { at: d.cellFillAt[i], ch: String.fromCodePoint(d.cellFillCh[i]) } : null,
      edit: str(d.cellEdit[i]),
    };
    if (d.extras.length) {
      this.extra ??= new Map(d.extras);
      const x = this.extra.get(i);
      if (x?.amba) cell.amba = { ...x.amba };
      if (x?.graphic) cell.graphic = { ...x.graphic };
      if (x?.bar) cell.bar = { ...x.bar };
      if (x?.pads) cell.pads = x.pads.map((p) => ({ ...p }));
    }
    this.views[i] = cell;
    return cell;
  }

  /** Every cell built (`decodeTile`'s `cells`); costs what `decodeTile` does. */
  cells(): TileCell[] {
    const out = new Array<TileCell>(this.cellCount);
    for (let i = 0; i < this.cellCount; i++) out[i] = this.cell(i);
    return out;
  }

  rowHidden(r: number): boolean {
    return this.data.hiddenRows[r] === 1;
  }

  colHidden(c: number): boolean {
    return this.data.hiddenCols[c] === 1;
  }

  /** This tile as `decodeTile` returns it (every cell built). */
  toTile(): Tile {
    const d = this.data;
    return {
      version: d.version, flags: d.flags, sheet: d.sheet, row0: d.row0, col0: d.col0, rowCount: d.rowCount, colCount: d.colCount,
      frozenRows: d.frozenRows, frozenCols: d.frozenCols, defaultRowHeight: d.defaultRowHeight, defaultColWidth: d.defaultColWidth,
      styles: d.styles, cells: this.cells(), merges: d.merges, rowHeights: d.rowHeights, hiddenRows: Array.from(d.hiddenRows, (b) => b === 1),
      colWidths: d.colWidths, hiddenCols: Array.from(d.hiddenCols, (b) => b === 1),
    };
  }
}

/** Whether a decoded tile is a {@link TileSoA} (else a {@link Tile} of `decodeTile`). */
export const isTileSoA = (t: Tile | TileSoA): t is TileSoA => t instanceof TileSoA;

/**
 * Decodes a tile into struct-of-arrays data (no per-cell object), the same bytes and errors
 * as {@link decodeTile}. Safe in a worker; post `tileSoATransfer(data)` as transferables and
 * wrap with `new TileSoA(data)` on the other side.
 */
export function decodeTileSoAData(input: ArrayBuffer | Uint8Array): TileSoAData {
  const bytes = ArrayBuffer.isView(input) ? new Uint8Array(input.buffer, input.byteOffset, input.byteLength) : new Uint8Array(input);
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const len = bytes.byteLength;
  let at = 0;
  const need = (n: number) => {
    if (at + n > len) throw new Error(`tile truncated at byte ${at}`);
  };
  const u8 = () => (need(1), dv.getUint8(at++));
  const u16 = () => (need(2), (at += 2), dv.getUint16(at - 2, true));
  const u32 = () => (need(4), (at += 4), dv.getUint32(at - 4, true));
  const f32 = () => (need(4), (at += 4), dv.getFloat32(at - 4, true));
  const f64 = () => (need(8), (at += 8), dv.getFloat64(at - 8, true));
  const color = () => {
    const v = u32();
    return v === 0 ? null : v;
  };

  need(4);
  const magic = String.fromCharCode(bytes[0], bytes[1], bytes[2], bytes[3]);
  at = 4;
  if (magic !== TILE_MAGIC) throw new Error("not a tile (bad magic)");
  const version = u16();
  if (version !== TILE_VERSION) throw new Error(`unsupported tile version ${version}`);
  const flags = u16();
  const sheet = u32();
  const row0 = u32();
  const col0 = u32();
  const rowCount = u32();
  const colCount = u32();
  const frozenRows = u32();
  const frozenCols = u32();
  const defaultRowHeight = f32();
  const defaultColWidth = f32();

  const nStrings = u32();
  // Each string takes at least its 4-byte length.
  need(nStrings * 4);
  const stringEnd = new Uint32Array(nStrings);
  const ranges = new Uint32Array(nStrings * 2);
  let packed = 0;
  for (let i = 0; i < nStrings; i++) {
    const n = u32();
    need(n);
    ranges[2 * i] = at;
    ranges[2 * i + 1] = n;
    at += n;
    packed += n;
    stringEnd[i] = packed;
  }
  const stringBytes = new Uint8Array(packed);
  for (let i = 0; i < nStrings; i++) {
    const from = ranges[2 * i];
    const piece = bytes.subarray(from, from + ranges[2 * i + 1]);
    stringBytes.set(piece, i === 0 ? 0 : stringEnd[i - 1]);
  }
  // Every string is valid UTF-8, as `decodeTile` requires (each on its own: a string cut in
  // the middle of a character must fail even if the next one completes it).
  for (let i = 0; i < nStrings; i++) utf8.decode(stringBytes.subarray(i === 0 ? 0 : stringEnd[i - 1], stringEnd[i]));
  const strCache = new Map<number, string>();
  const strAt = (k: number) => {
    let v = strCache.get(k);
    if (v === undefined) {
      v = utf8.decode(stringBytes.subarray(k === 0 ? 0 : stringEnd[k - 1], stringEnd[k]));
      strCache.set(k, v);
    }
    return v;
  };
  /** A string index, checked. */
  const sid = (i: number) => {
    if (i >= nStrings) throw new Error(`bad string index ${i}`);
    return i;
  };

  const nStyles = u32();
  const styles: TileStyle[] = new Array(nStyles);
  for (let i = 0; i < nStyles; i++) {
    const fontName = strAt(sid(u32()));
    const fontSize = f32();
    const ff = u8();
    const h = u8();
    const v = u8();
    const af = u8();
    const indent = u8();
    const numFlags = u8();
    const rotation = u16();
    const fontColor = color();
    const fill = color();
    const borders = [0, 1, 2, 3].map(() => {
      const code = u8();
      const style = BORDER_STYLES[code];
      if (!style) throw new Error(`bad border style ${code}`);
      return { style, color: color() };
    }) as TileStyle["borders"];
    styles[i] = {
      fontName,
      fontSize,
      bold: (ff & 1) !== 0,
      italic: (ff & 2) !== 0,
      strike: (ff & 4) !== 0,
      underline: UNDERLINES[(ff >> 3) & 7] ?? "none",
      vertAlign: (["baseline", "superscript", "subscript"] as const)[(ff >> 6) & 3] ?? "baseline",
      hAlign: H_ALIGN[h] ?? "general",
      vAlign: V_ALIGN[v] ?? "bottom",
      wrap: (af & 1) !== 0,
      shrink: (af & 2) !== 0,
      indent,
      general: (numFlags & 1) !== 0,
      rotation,
      fontColor,
      fill,
      borders,
    };
  }

  const n = u32();
  // A cell takes at least 8 bytes: a count past the bytes left is a truncated tile.
  need(n * 8);
  const cellRow = new Uint32Array(n);
  const cellCol = new Uint32Array(n);
  const cellStyle = new Uint16Array(n);
  const cellKind = new Uint8Array(n);
  const cellFlags = new Uint8Array(n);
  const cellNumber = new Float64Array(n);
  const cellValue = new Int32Array(n).fill(-1);
  const cellText = new Int32Array(n).fill(-1);
  const cellFormula = new Int32Array(n).fill(-1);
  const cellEdit = new Int32Array(n).fill(-1);
  const cellColor = new Uint32Array(n);
  const cellFillAt = new Uint32Array(n);
  const cellFillCh = new Uint32Array(n);
  let row = row0;
  for (let i = 0; i < n; i++) {
    row += u16();
    cellRow[i] = row;
    cellCol[i] = col0 + u16();
    const kind = u8();
    const cf = u8();
    cellKind[i] = kind;
    cellFlags[i] = cf;
    cellStyle[i] = u16();
    switch (kind) {
      case 0: case 3: break;
      case 1: cellNumber[i] = f64(); break;
      case 2: case 4: cellValue[i] = sid(u32()); break;
      default: throw new Error(`bad cell kind ${kind}`);
    }
    if (kind !== 0) cellText[i] = sid(u32());
    if (cf & CELL_FORMULA) cellFormula[i] = sid(u32());
    if (cf & CELL_COLOR) cellColor[i] = u32();
    if (cf & CELL_FILL) {
      const fa = u32();
      const ch = u32();
      // As `String.fromCodePoint` in `decodeTile`: a bad code point is a bad tile.
      if (ch > 0x10ffff) throw new RangeError(`Invalid code point ${ch}`);
      cellFillAt[i] = fa;
      cellFillCh[i] = ch;
    }
    if (cf & CELL_EDIT) cellEdit[i] = sid(u32());
  }

  const nMerges = u32();
  const merges: TileMerge[] = new Array(nMerges);
  for (let i = 0; i < nMerges; i++) {
    merges[i] = { firstRow: u32(), firstCol: u32(), lastRow: u32(), lastCol: u32() };
  }
  const rowHeights = new Float32Array(rowCount);
  for (let i = 0; i < rowCount; i++) rowHeights[i] = f32();
  const bits = (count: number) => {
    const bl = Math.ceil(count / 8);
    need(bl);
    const out = new Uint8Array(count);
    for (let i = 0; i < count; i++) out[i] = (bytes[at + (i >> 3)] >> (i & 7)) & 1;
    at += bl;
    return out;
  };
  const hiddenRows = bits(rowCount);
  const colWidths = new Float32Array(colCount);
  for (let i = 0; i < colCount; i++) colWidths[i] = f32();
  const hiddenCols = bits(colCount);

  const extra = new Map<number, TileCellExtra>();
  const byPos = new Map<number, number>();
  const cellAtPos = (r: number, c: number) => byPos.get((r - row0) * colCount + (c - col0));
  const extraOf = (i: number) => {
    let x = extra.get(i);
    if (!x) extra.set(i, (x = {}));
    return x;
  };
  // Section 7 (optional): formula cells whose value the crate computed, or may be out of date.
  if (at < len) {
    for (let i = 0; i < n; i++) byPos.set((cellRow[i] - row0) * colCount + (cellCol[i] - col0), i);
    const k = u32();
    for (let i = 0; i < k; i++) {
      const r = u32();
      const c = u32();
      const note = strAt(sid(u32()));
      const ci = cellAtPos(rowOfComputed(r), c);
      if (ci !== undefined) extraOf(ci).amba = computedOf(r, note);
    }
  }
  // Sections 8 and 9 (optional): pattern fills by style, cell graphics.
  if (at < len) {
    const nPatterns = u32();
    for (let i = 0; i < nPatterns; i++) {
      const style = u16();
      const code = u8();
      const name = PATTERNS[code];
      if (!name) throw new Error(`bad pattern ${code}`);
      const fg = u32();
      const bg = u32();
      if (styles[style]) styles[style].pattern = { name, fg, bg };
    }
    const nGraphics = u32();
    for (let i = 0; i < nGraphics; i++) {
      const r = u32();
      const c = u32();
      const kind = u8();
      let graphic: TileGraphic;
      if (kind === 1) graphic = { kind: "dataBar", start: f32(), end: f32(), color: u32() };
      else if (kind === 2) {
        graphic = { kind: "icon", set: u32(), index: u32() };
        u32();
      } else throw new Error(`bad cell graphic kind ${kind}`);
      const ci = cellAtPos(r, c);
      if (ci !== undefined) addGraphic(extraOf(ci), graphic);
    }
  }
  // Section 10 (optional): blanks of `_x` and `?` in display texts.
  if (at < len) {
    const k = u32();
    for (let i = 0; i < k; i++) {
      const r = u32();
      const c = u32();
      const m = u8();
      const pads: TilePad[] = new Array(m);
      for (let j = 0; j < m; j++) pads[j] = { at: u32(), ch: String.fromCodePoint(u32()) };
      const ci = cellAtPos(r, c);
      if (ci !== undefined && m > 0) extraOf(ci).pads = pads;
    }
  }
  if (at !== len) throw new Error(`${len - at} trailing bytes`);

  return {
    version, flags, sheet, row0, col0, rowCount, colCount, frozenRows, frozenCols, defaultRowHeight, defaultColWidth,
    stringBytes, stringEnd, styles, merges, rowHeights, hiddenRows, colWidths, hiddenCols,
    cellCount: n, cellRow, cellCol, cellStyle, cellKind, cellFlags, cellNumber, cellValue, cellText, cellFormula, cellEdit,
    cellColor, cellFillAt, cellFillCh,
    extras: [...extra].sort((a, b) => a[0] - b[0]),
  };
}

/** {@link decodeTile} as struct-of-arrays: same input, same errors, cells built lazily. */
export function decodeTileSoA(input: ArrayBuffer | Uint8Array): TileSoA {
  return new TileSoA(decodeTileSoAData(input));
}
