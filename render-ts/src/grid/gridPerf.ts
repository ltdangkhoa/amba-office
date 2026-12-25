/**
 * Types of a canvas grid's timing hooks: scroll events, painted frames, tile requests and tile
 * answers. Types only. A host that measures passes a sink; one that does not passes none, and
 * nothing is measured.
 */

export interface PerfFrame {
  /** rAF callback start and paint end (performance.now()). */
  t0: number;
  t1: number;
  /** End of the microtasks queued by the frame (Vue's re-render of the viewer included). */
  settled?: number;
  /** Time inside `paintFrame` alone. */
  paintMs: number;
  left: number;
  top: number;
  /** Visible tiles of the frame, and how many of them were not loaded (placeholders). */
  visible: number;
  missing: number;
  /** Text-measure cache misses so far (all frames). */
  measureMisses: number;
  canvasResized: boolean;
  /** With `rasterProbe`: time a 1-pixel read waited for the canvas to be drawn. */
  rasterMs?: number;
}

export interface PerfTile {
  key: number;
  /** Request sent, answer arrived, decoded (performance.now()). */
  sent: number;
  arrived: number;
  decoded: number;
  bytes: number;
  /** In the visible set of the viewport current when it arrived. */
  visible: boolean;
  /** Dropped (no longer wanted, or the file changed). */
  dropped: boolean;
}

export interface PerfRequest {
  t: number;
  visible: number;
  /** Tiles newly queued (visible + prefetch) by this viewport change. */
  queued: number;
}

/** A layout the grid put on screen: the head of a large sheet, or the whole sheet. */
export interface PerfLayout {
  t: number;
  sheetIndex: number;
  fileVersion: string | undefined;
  complete: boolean;
  rowsRead: number | null;
  lastRow: number | null;
}

export interface GridPerfSink {
  /** Reads one pixel after each paint to time the rasterization (changes the timing: a probe pass only). */
  rasterProbe?: boolean;
  scroll?(t: number): void;
  frame?(f: PerfFrame): void;
  tile?(t: PerfTile): void;
  request?(r: PerfRequest): void;
}
