/*
 * A host may keep its own copy of this module; keep both in step.
 */
/**
 * Encoder of tile format v1, the inverse of `tileCodec.decodeTile`. Hosts get
 * tiles from Rust; this one only serves tests and mocks, so the canvas grid can be exercised
 * (and timed) in a browser without the backend. Test helper only (not published).
 */
import { BORDER_STYLES, CELL_COLOR, CELL_EDIT, CELL_FILL, CELL_FORMULA, CELL_TRUE, COMPUTED_OUTDATED, H_ALIGN, PATTERNS, UNDERLINES, V_ALIGN, type TileGraphic, type TileStyle } from "./tileCodec.js";

export interface EncCell {
  row: number;
  col: number;
  value: number | string | boolean | null | { error: string };
  /** Display text; defaults to the value as text. */
  text?: string;
  style?: number;
  formula?: string;
  color?: number;
  /** Alignment under `general`; defaults to right for numbers, center for booleans and errors. */
  align?: "left" | "right" | "center";
  fill?: { at: number; ch: string };
  /** Editor text of a number. */
  edit?: string;
  /** Computed by the crate: `""` when computed, else why not. */
  amba?: string;
  /** The value may be out of date (section 7); with `amba: ""` it was computed from such a one. */
  outdated?: boolean;
  /** The text reads as a number. */
  numberText?: boolean;
  /** A data bar or icon (section 9). */
  graphic?: TileGraphic;
  bar?: TileGraphic;
  /** Blanks of `_x` and `?` (section 10). */
  pads?: Array<{ at: number; ch: string }>;
}

export interface EncTile {
  sheet?: number;
  row0: number;
  col0: number;
  rowCount: number;
  colCount: number;
  gridLines?: boolean;
  frozenRows?: number;
  frozenCols?: number;
  defaultRowHeight?: number;
  defaultColWidth?: number;
  styles?: Array<Partial<TileStyle>>;
  cells?: EncCell[];
  merges?: Array<{ firstRow: number; firstCol: number; lastRow: number; lastCol: number }>;
  rowHeight?: (row: number) => number;
  rowHidden?: (row: number) => boolean;
  colWidth?: (col: number) => number;
  colHidden?: (col: number) => boolean;
}

class Writer {
  private buf = new Uint8Array(1024);
  private dv = new DataView(this.buf.buffer);
  at = 0;
  private need(n: number) {
    if (this.at + n <= this.buf.length) return;
    let len = this.buf.length * 2;
    while (len < this.at + n) len *= 2;
    const next = new Uint8Array(len);
    next.set(this.buf);
    this.buf = next;
    this.dv = new DataView(next.buffer);
  }
  u8(v: number) {
    this.need(1);
    this.dv.setUint8(this.at++, v);
  }
  u16(v: number) {
    this.need(2);
    this.dv.setUint16(this.at, v, true);
    this.at += 2;
  }
  u32(v: number) {
    this.need(4);
    this.dv.setUint32(this.at, v >>> 0, true);
    this.at += 4;
  }
  f32(v: number) {
    this.need(4);
    this.dv.setFloat32(this.at, v, true);
    this.at += 4;
  }
  f64(v: number) {
    this.need(8);
    this.dv.setFloat64(this.at, v, true);
    this.at += 8;
  }
  bytes(b: Uint8Array) {
    this.need(b.length);
    this.buf.set(b, this.at);
    this.at += b.length;
  }
  bits(n: number, f: (i: number) => boolean) {
    const len = Math.ceil(n / 8);
    this.need(len);
    for (let i = 0; i < len; i++) this.buf[this.at + i] = 0;
    for (let i = 0; i < n; i++) if (f(i)) this.buf[this.at + (i >> 3)] |= 1 << (i & 7);
    this.at += len;
  }
  done(): ArrayBuffer {
    return this.buf.slice(0, this.at).buffer;
  }
}

const enc = new TextEncoder();
const idx = <T>(list: readonly T[], v: T | undefined, dflt: number) => (v === undefined ? dflt : Math.max(0, list.indexOf(v)));

export function encodeTile(t: EncTile): ArrayBuffer {
  const strings: string[] = [];
  const ids = new Map<string, number>();
  const sid = (s: string) => {
    let i = ids.get(s);
    if (i === undefined) {
      i = strings.length;
      strings.push(s);
      ids.set(s, i);
    }
    return i;
  };
  const styles = t.styles ?? [];
  const styleRecs = styles.map((s) => ({ ...s, nameId: sid(s.fontName ?? "Calibri") }));
  const cells = [...(t.cells ?? [])].sort((a, b) => a.row - b.row || a.col - b.col);

  const body = new Writer();
  const computed: Array<[number, number, number]> = [];
  let prev = t.row0;
  for (const c of cells) {
    const v = c.value;
    const kind = v === null ? 0 : typeof v === "number" ? 1 : typeof v === "string" ? 2 : typeof v === "boolean" ? 3 : 4;
    const align = c.align ?? (kind === 1 ? "right" : kind >= 3 ? "center" : "left");
    let flags = align === "right" ? 1 : align === "center" ? 2 : 0;
    if (c.formula) flags |= CELL_FORMULA;
    if (c.color) flags |= CELL_COLOR;
    if (v === true || c.numberText) flags |= CELL_TRUE;
    if (c.fill) flags |= CELL_FILL;
    if (c.edit !== undefined) flags |= CELL_EDIT;
    body.u16(c.row - prev);
    body.u16(c.col - t.col0);
    body.u8(kind);
    body.u8(flags);
    body.u16(c.style ?? 0);
    if (kind === 1) body.f64(v as number);
    else if (kind === 2) body.u32(sid(v as string));
    else if (kind === 4) body.u32(sid((v as { error: string }).error));
    if (kind !== 0) {
      const text = c.text ?? (kind === 3 ? (v ? "TRUE" : "FALSE") : kind === 4 ? (v as { error: string }).error : String(v));
      body.u32(sid(text));
    }
    if (c.formula) body.u32(sid(c.formula));
    if (c.color) body.u32(c.color);
    if (c.fill) {
      body.u32(c.fill.at);
      body.u32(c.fill.ch.codePointAt(0) ?? 32);
    }
    if (c.edit !== undefined) body.u32(sid(c.edit));
    if (c.amba !== undefined) computed.push([c.row, c.col, sid(c.amba)]);
    if (c.outdated) computed.push([c.row + COMPUTED_OUTDATED, c.col, sid("")]);
    prev = c.row;
  }

  const w = new Writer();
  w.bytes(enc.encode("AMBT"));
  w.u16(1);
  w.u16((t.gridLines ?? true ? 2 : 0) | (t.frozenRows || t.frozenCols ? 4 : 0));
  for (const v of [t.sheet ?? 0, t.row0, t.col0, t.rowCount, t.colCount, t.frozenRows ?? 0, t.frozenCols ?? 0]) w.u32(v);
  w.f32(t.defaultRowHeight ?? 15);
  w.f32(t.defaultColWidth ?? 9.140625);
  w.u32(strings.length);
  for (const s of strings) {
    const b = enc.encode(s);
    w.u32(b.length);
    w.bytes(b);
  }
  w.u32(styleRecs.length);
  for (const s of styleRecs) {
    w.u32(s.nameId);
    w.f32(s.fontSize ?? 11);
    const ff = (s.bold ? 1 : 0) | (s.italic ? 2 : 0) | (s.strike ? 4 : 0) | (idx(UNDERLINES, s.underline, 0) << 3) | (["baseline", "superscript", "subscript"].indexOf(s.vertAlign ?? "baseline") << 6);
    w.u8(ff);
    w.u8(idx(H_ALIGN, s.hAlign, 0));
    w.u8(idx(V_ALIGN, s.vAlign, 2));
    w.u8((s.wrap ? 1 : 0) | (s.shrink ? 2 : 0));
    w.u8(s.indent ?? 0);
    w.u8(s.general ? 1 : 0);
    w.u16(s.rotation ?? 0);
    w.u32(s.fontColor ?? 0);
    w.u32(s.fill ?? 0);
    for (let i = 0; i < 4; i++) {
      const e = s.borders?.[i];
      w.u8(idx(BORDER_STYLES, e?.style, 0));
      w.u32(e?.color ?? 0);
    }
  }
  w.u32(cells.length);
  w.bytes(new Uint8Array(body.done()));
  const merges = t.merges ?? [];
  w.u32(merges.length);
  for (const m of merges) for (const v of [m.firstRow, m.firstCol, m.lastRow, m.lastCol]) w.u32(v);
  for (let i = 0; i < t.rowCount; i++) w.f32(t.rowHeight?.(t.row0 + i) ?? t.defaultRowHeight ?? 15);
  w.bits(t.rowCount, (i) => t.rowHidden?.(t.row0 + i) ?? false);
  for (let i = 0; i < t.colCount; i++) w.f32(t.colWidth?.(t.col0 + i) ?? t.defaultColWidth ?? 9.140625);
  w.bits(t.colCount, (i) => t.colHidden?.(t.col0 + i) ?? false);
  const patterns = styles.flatMap((s, i) => (s.pattern ? [{ i, p: s.pattern }] : []));
  const graphics = cells.flatMap((c) => [c.bar, c.graphic].flatMap((graphic) => (graphic ? [{ row: c.row, col: c.col, graphic }] : [])));
  const padded = cells.filter((c) => c.pads?.length);
  const extras = patterns.length > 0 || graphics.length > 0 || padded.length > 0;
  if (computed.length || extras) {
    w.u32(computed.length);
    for (const v of computed.flat()) w.u32(v);
  }
  if (extras) {
    w.u32(patterns.length);
    for (const { i, p } of patterns) {
      w.u16(i);
      w.u8(PATTERNS.indexOf(p.name));
      w.u32(p.fg);
      w.u32(p.bg);
    }
    w.u32(graphics.length);
    for (const c of graphics) {
      const g = c.graphic!;
      w.u32(c.row);
      w.u32(c.col);
      if (g.kind === "dataBar") {
        w.u8(1);
        w.f32(g.start);
        w.f32(g.end);
        w.u32(g.color);
      } else {
        w.u8(2);
        w.u32(g.set);
        w.u32(g.index);
        w.u32(0);
      }
    }
  }
  if (padded.length) {
    w.u32(padded.length);
    for (const c of padded) {
      w.u32(c.row);
      w.u32(c.col);
      w.u8(c.pads!.length);
      for (const p of c.pads!) {
        w.u32(p.at);
        w.u32(p.ch.codePointAt(0) ?? 32);
      }
    }
  }
  return w.done();
}
