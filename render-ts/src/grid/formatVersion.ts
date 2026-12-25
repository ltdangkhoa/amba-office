/**
 * Pairing of this renderer with the crate: the tile and sheet layout wire format version.
 *
 * The crate's `xlsx::tile_codec::TILE_FORMAT_VERSION` moves with every change of AMBT tiles or the
 * sheet layout JSON that an older renderer would misread, and the layout JSON carries it as
 * `formatVersion`. Hosts fetch a sheet's layout before its tiles, so `GridViewer` checks it
 * there and fails with a clear message when the crate and this package do not match, instead
 * of misreading a tile. Bump {@link TILE_FORMAT_VERSION} together with the crate's.
 */

/** This package's version (`package.json`), for messages. */
export const RENDER_VERSION = "0.4.1";

/** The tile and layout wire format this renderer reads (the crate's `TILE_FORMAT_VERSION`). */
export const TILE_FORMAT_VERSION = 1;

/** A layout of another tile format than this renderer reads. */
export class TileFormatError extends Error {
  constructor(
    /** The format this renderer reads ({@link TILE_FORMAT_VERSION}). */
    readonly expected: number,
    /** The layout's `formatVersion`. */
    readonly got: number,
  ) {
    super(`amba-office-render ${RENDER_VERSION} expects tile format ${expected}, got ${got}: upgrade crate and render together`);
    this.name = "TileFormatError";
  }
}

/** The message `checkTileFormat` warns with for a layout without `formatVersion`. */
export const NO_FORMAT_VERSION =
  `amba-office-render ${RENDER_VERSION}: the sheet layout has no formatVersion (a crate older than 0.9.0); ` +
  `assuming tile format ${TILE_FORMAT_VERSION}. Upgrade crate and render together.`;

/**
 * Checks a sheet layout's `formatVersion`: throws {@link TileFormatError} for another version;
 * for none (a crate before the field) calls `warn` with {@link NO_FORMAT_VERSION} and returns
 * false, so a caller can warn once. True when the version matches.
 */
export function checkTileFormat(layout: { formatVersion?: number | null }, warn?: (message: string) => void): boolean {
  const got = layout.formatVersion;
  if (got === undefined || got === null) {
    warn?.(NO_FORMAT_VERSION);
    return false;
  }
  if (got !== TILE_FORMAT_VERSION) throw new TileFormatError(TILE_FORMAT_VERSION, got);
  return true;
}
