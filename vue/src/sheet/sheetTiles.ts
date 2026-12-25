/**
 * The cells of a sheet, each block asked for with the file version of the layout it belongs to. The
 * file may have changed since that layout was read: the host then marks the block, and the grid
 * shows it, reads the layout again, and places no text by it (`sound`).
 */
import { createTileClient, TILE_FLAG_OTHER_VERSION, tileCellSource, type CellSource, type Tile, type TileClient, type TileClientOptions, type OfficeLocale } from "amba-office-render";
import type { SheetSource } from "./sheetPorts";

/** A layout is read again at once. When its cells are of another version, too, after this; each time in vain doubles it. */
const RETRY_MS = 1000;
const RETRY_MAX_MS = 16_000;

/** The cells of one layout. */
export interface SheetTiles {
  readonly client: TileClient;
  /** The loaded cells that are of the layout's version. */
  readonly sound: CellSource;
  /** Some cells are of another version; found out during the layout read of the number `since`. */
  differs: boolean;
  since: number;
  /** Dropped: late answers count for nothing. */
  gone: boolean;
}

export function createSheetTiles(o: {
  shown: () => SheetTiles | null;
  /** The number of the last layout read. */
  reads: () => number;
  /** Another layout is being read, or its cells are. */
  busy: () => boolean;
  reread: () => Promise<void>;
}) {
  /** Layouts in a row whose cells were of another version. */
  let inARow = 0;
  let timer: ReturnType<typeof setTimeout> | null = null;

  function open(file: SheetSource, sheet: string | null, locale: OfficeLocale, version: string | undefined, options: Omit<TileClientOptions, "fetchTile">): SheetTiles {
    const others = new WeakSet<Tile>();
    const client = createTileClient({
      ...options,
      fetchTile: (r) => (version ? file.tile(sheet, r, locale, version) : file.tile(sheet, r, locale)),
      onDecoded(tile) {
        if (tile.flags & TILE_FLAG_OTHER_VERSION) {
          others.add(tile);
          differs(t);
        }
        options.onDecoded?.(tile);
      },
    });
    const soundAt = (row: number, col: number) => {
      const tile = client.tileAt(row, col);
      return tile && t.differs && others.has(tile) ? undefined : tile;
    };
    const t: SheetTiles = { client, sound: tileCellSource(soundAt, client.tileCols), differs: false, since: 0, gone: false };
    return t;
  }

  function differs(t: SheetTiles) {
    if (t.gone || t.differs) return;
    t.differs = true;
    t.since = o.reads();
    inARow++;
    if (t === o.shown()) follow();
  }

  /** Reads the layout again when the cells shown are of another version. */
  function follow() {
    if (!o.shown()?.differs) return;
    if (inARow > 1) return later();
    // Not in the middle of what is going on.
    void Promise.resolve().then(() => {
      if (o.shown()?.differs && !o.busy()) void o.reread();
    });
  }

  function later() {
    if (timer) return;
    const wait = Math.min(RETRY_MS * 2 ** Math.max(0, inARow - 2), RETRY_MAX_MS);
    timer = setTimeout(() => {
      timer = null;
      if (!o.shown()?.differs) return;
      if (o.busy()) later();
      else void o.reread();
    }, wait);
  }

  /** Every block on screen is here. */
  function filled(t: SheetTiles) {
    if (!t.differs) inARow = 0;
  }

  function drop(t: SheetTiles | null) {
    if (!t) return;
    t.gone = true;
    t.client.clear();
  }

  /** Another file or sheet is shown, or the grid closes. */
  function reset() {
    inARow = 0;
    if (timer) clearTimeout(timer);
    timer = null;
  }

  return { open, follow, later, filled, drop, reset };
}
