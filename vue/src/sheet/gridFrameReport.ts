/** Development only: what one painted frame cost, for the perf recorder (`SheetGridPort.perf`). */
import type { GridContext, GridPerfSink, PerfFrame, TileClient, Viewport } from "amba-office-render";

/** Waits for the canvas to be rasterized, by reading one pixel. */
export function rasterTime(c: GridContext): number | undefined {
  const read = (c as Partial<CanvasRenderingContext2D>).getImageData;
  if (!read) return undefined;
  const t = performance.now();
  read.call(c, 0, 0, 1, 1);
  return performance.now() - t;
}

/** Reports the frame with its tiles on screen, and how many of them are placeholders. */
export function reportFrame(perf: GridPerfSink, frame: Omit<PerfFrame, "t1" | "visible" | "missing">, c: TileClient | undefined, rects: Viewport[]) {
  const seen = new Set<number>();
  let missing = 0;
  if (c) {
    for (const r of rects) {
      for (let tr = Math.floor(r.firstRow / c.tileRows); tr <= Math.floor(r.lastRow / c.tileRows); tr++)
        for (let tc = Math.floor(r.firstCol / c.tileCols); tc <= Math.floor(r.lastCol / c.tileCols); tc++) {
          const k = tr * 65536 + tc;
          if (seen.has(k)) continue;
          seen.add(k);
          if (!c.tileAt(tr * c.tileRows, tc * c.tileCols)) missing++;
        }
    }
  }
  const f: PerfFrame = { ...frame, t1: performance.now(), visible: seen.size, missing };
  // Queued after Vue's flush of this frame's `view` change: the end of the frame's JS.
  queueMicrotask(() => {
    f.settled = performance.now();
    perf.frame?.(f);
  });
}
