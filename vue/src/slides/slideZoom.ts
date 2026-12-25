/**
 * Zoom steps of the slide view (⌘+ / ⌘− and the zoom buttons). The fit size is one of the
 * stops, as in PowerPoint: zooming out from a close-up lands on fit when fit is the next size
 * down, even when fit is below the 50 % floor of the fixed steps (a narrow window).
 */

export const ZOOMS = [50, 67, 75, 90, 100, 110, 125, 150, 175, 200];
export type ZoomMode = "fit" | number;

/** The zoom one step from `cur` percent in direction `dir`, with the fit size at `fit` percent. */
export function nextZoom(cur: number, dir: 1 | -1, fit: number): ZoomMode {
  if (dir > 0) return ZOOMS.find((z) => z > cur) ?? 200;
  const lower = [...ZOOMS].reverse().find((z) => z < cur);
  // Fit wins when it sits between here and the next fixed step down (or below every step).
  if (fit < cur - 0.5 && (lower === undefined || fit > lower + 0.5)) return "fit";
  if (lower !== undefined) return lower;
  // Nothing smaller: stay at fit when already there (below 50 %), else at the floor.
  return fit <= cur + 0.5 ? "fit" : 50;
}
