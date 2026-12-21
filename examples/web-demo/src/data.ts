/**
 * The demo's in-memory transport. A real host answers `fetchTile`, `fetchDrawings` and
 * `findCells` from the crate (`sheet_tile`, `sheet_drawings_json`, `sheet_find`) over its own
 * IPC; here `examples/web_demo_data.rs` wrote those answers to `public/data/` ahead of time,
 * and this file loads them once and serves them from memory.
 */
import {
  cellMatches,
  decodeTile,
  registerFonts,
  type GridFindOptions,
  type SheetLayoutJson,
  type Span,
  type Tile,
} from "amba-office-render";

interface Manifest {
  sheets: { name: string; layout: string; tiles: { rows: Span; cols: Span; file: string }[]; drawings: string | null }[];
  fonts: { family: string; weight: number; italic: boolean; syntheticBold: boolean; syntheticItalic: boolean; file: string }[];
}

export interface DemoSheet {
  name: string;
  layout: SheetLayoutJson;
  /** AMBT bytes by `"r0-r1:c0-c1"`. */
  tiles: Map<string, Uint8Array>;
  drawings: string | null;
}

const spanKey = (rows: Span, cols: Span) => `${rows[0]}-${rows[1]}:${cols[0]}-${cols[1]}`;

async function get(base: string, file: string): Promise<Response> {
  const res = await fetch(base + file);
  if (!res.ok) throw new Error(`${file}: ${res.status} (run the web_demo_data example first)`);
  return res;
}

/** Loads every file of the manifest and registers the fonts. */
export async function loadDemo(base = `${import.meta.env.BASE_URL}data/`): Promise<DemoSheet[]> {
  const manifest = (await (await get(base, "manifest.json")).json()) as Manifest;
  const bytes = async (file: string) => new Uint8Array(await (await get(base, file)).arrayBuffer());
  const faces = await Promise.all(manifest.fonts.map(async (f) => ({ ...f, data: (await bytes(f.file)).buffer as ArrayBuffer })));
  await registerFonts(faces);
  return Promise.all(
    manifest.sheets.map(async (s) => {
      const tiles = new Map<string, Uint8Array>();
      for (const t of s.tiles) tiles.set(spanKey(t.rows, t.cols), await bytes(t.file));
      return {
        name: s.name,
        layout: (await (await get(base, s.layout)).json()) as SheetLayoutJson,
        tiles,
        drawings: s.drawings ? await (await get(base, s.drawings)).text() : null,
      };
    }),
  );
}

/** `GridViewer.fetchTile`: the tile written for exactly that block. */
export async function fetchTile(sheet: DemoSheet, rows: Span, cols: Span, signal: AbortSignal): Promise<Uint8Array> {
  signal.throwIfAborted();
  const tile = sheet.tiles.get(spanKey(rows, cols));
  if (!tile) throw new Error(`no tile for rows ${rows} cols ${cols}`);
  return tile;
}

/** `GridViewer.fetchDrawings`: the sheet's `sheet_drawings_json`, or none. */
export async function fetchDrawings(sheet: DemoSheet): Promise<string> {
  return sheet.drawings ?? '{"drawings":[],"fonts":[]}';
}

const decoded = new WeakMap<DemoSheet, Tile[]>();

/** `GridViewer.findCells`: the cells whose shown text matches, row-major (the crate's `sheet_find`). */
export async function findCells(sheet: DemoSheet, query: string, opts: GridFindOptions): Promise<Array<[number, number]>> {
  let tiles = decoded.get(sheet);
  if (!tiles) decoded.set(sheet, (tiles = [...sheet.tiles.values()].map((b) => decodeTile(b))));
  const out: Array<[number, number]> = [];
  for (const t of tiles) for (const c of t.cells) if (c.text && cellMatches(c.text, query, opts)) out.push([c.row, c.col]);
  return out.sort((a, b) => a[0] - b[0] || a[1] - b[1]);
}

/** A column's distinct shown values under the header row, for the filter popover. */
export function columnValues(sheet: DemoSheet, col: number, firstRow: number, lastRow: number): string[] {
  let tiles = decoded.get(sheet);
  if (!tiles) decoded.set(sheet, (tiles = [...sheet.tiles.values()].map((b) => decodeTile(b))));
  const seen = new Set<string>();
  for (const t of tiles) for (const c of t.cells) if (c.col === col && c.row > firstRow && c.row <= lastRow && c.text) seen.add(c.text);
  return [...seen].sort((a, b) => a.localeCompare(b, undefined, { numeric: true }));
}
