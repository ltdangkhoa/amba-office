/**
 * What the WebView still holds after the Office files are closed, from the app's own counters
 * (`window.__ambaMemStats`, development builds): `live.*` (viewers and decoded documents not yet
 * collected), the caches' providers and the live dev hooks. JavaScriptCore has no
 * `gc()` for pages: `collect` allocates short-lived garbage until a full collection runs and the
 * finalizers of the freed objects have reported.
 */
import { sleep } from "./dom";

function memStats(): Record<string, number> {
  const read = (window as unknown as { __ambaMemStats?: () => Record<string, number> }).__ambaMemStats;
  if (!read) throw new Error("no memory counters (dev hook __ambaMemStats missing)");
  return read();
}

/** Holder counts that must be 0 once every Office file is closed. */
export const HOLDER_KEYS = /^(live\.|previewEntries$|previewBytes$|tilesBytes$|slidesBitmaps$|pdfViewers$|(WordViewers|CanvasGrids|SlideViewers)Live$)/;

/**
 * Makes ~`mb` MB of small objects `rounds` times, yielding between rounds, and drops them all at the end.
 * What is dropped at once is found by a collection of the new objects alone, which leaves a closed viewer
 * where it is; a heap that grows makes the engine look at all of it.
 */
export async function collect(rounds = 6, mb = 48): Promise<void> {
  const held: Array<Array<{ i: number; s: string }>> = [];
  for (let r = 0; r < rounds; r++) {
    const junk: Array<{ i: number; s: string }> = [];
    const n = (mb * 1024 * 1024) / 64;
    for (let i = 0; i < n; i++) junk.push({ i, s: `x${i}` });
    held.push(junk);
    await sleep(120);
  }
  held.length = 0;
  await sleep(120);
}

/** The holder counts above 0 (none: an empty object). */
export function holdersLeft(stats: Record<string, number> = memStats()): Record<string, number> {
  const out: Record<string, number> = {};
  for (const [k, v] of Object.entries(stats)) if (HOLDER_KEYS.test(k) && v > 0) out[k] = v;
  return out;
}

/**
 * Collects until no holder is left or `timeoutMs` passed; returns what is left and every
 * `live.*` count (with zeros) for the report.
 */
export async function holdersAfterCollect(timeoutMs = 30_000): Promise<{ left: Record<string, number>; live: Record<string, number>; ms: number }> {
  const t0 = performance.now();
  let left = holdersLeft();
  while (Object.keys(left).length && performance.now() - t0 < timeoutMs) {
    await collect();
    left = holdersLeft();
  }
  const live = Object.fromEntries(Object.entries(memStats()).filter(([k]) => k.startsWith("live.")));
  return { left, live, ms: Math.round(performance.now() - t0) };
}

export const fmtHolders = (h: Record<string, number>) => (Object.keys(h).length ? Object.entries(h).map(([k, v]) => `${k} ${v}`).join(", ") : "none");
