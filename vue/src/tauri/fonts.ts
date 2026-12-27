/**
 * The fonts that stand in for Calibri, Cambria, Arial, Times New Roman and Courier New. The plugin
 * has them; the page loads a family when a cell first needs it. A canvas does not wait for a
 * font, so the grids are told when one has arrived and paint again.
 */
import { registerFonts, setFontRequester } from "amba-office-render";
import { installDocumentFonts } from "../document/fonts";
import { commands, type FontFace } from "./commands";

/** How long the first paint waits for the font of a new workbook. */
const PRELOAD_MS = 800;

const listeners = new Set<() => void>();
const loading = new Map<number, Promise<void>>();
const seen = new Set<string>();
let faces: Promise<FontFace[]> | null = null;

const listFaces = () =>
  (faces ??= commands.fontFaces().catch((e: unknown) => {
    faces = null;
    throw e;
  }));

function load(f: FontFace): Promise<void> {
  const known = loading.get(f.face);
  if (known) return known;
  const loaded = (async () => {
    const data = await commands.font(f.face);
    const { failed } = await registerFonts([{ family: f.family, weight: f.weight, italic: f.italic, data }]);
    if (failed.length) throw failed[0].error;
  })();
  loading.set(f.face, loaded);
  return loaded;
}

/** Loads the faces that `wanted` picks. A failure leaves the browser's own font. */
async function loadWhere(wanted: (f: FontFace) => boolean): Promise<void> {
  try {
    const fresh = (await listFaces()).filter((f) => wanted(f) && !loading.has(f.face));
    if (!fresh.length) return;
    await Promise.all(fresh.map(load));
    for (const cb of [...listeners]) cb();
  } catch (e) {
    console.warn("A font could not be loaded:", e);
  }
}

/** Calls `cb` when requested fonts have loaded; returns the stop function. */
export function onFontsLoaded(cb: () => void): () => void {
  listeners.add(cb);
  return () => listeners.delete(cb);
}

/** Starts loading the families that a CSS font names and the plugin has. */
export function requestFonts(cssFont: string): void {
  if (seen.has(cssFont)) return;
  seen.add(cssFont);
  const names = cssFont.replace(/["']/g, "").toLowerCase();
  void loadWhere((f) => names.includes(f.family.toLowerCase()));
}

/** Excel's default font, regular and bold, before the first paint. Never rejects. */
export async function preloadFonts(): Promise<void> {
  const first = loadWhere((f) => f.family === "Carlito" && !f.italic);
  await Promise.race([first, new Promise((done) => setTimeout(done, PRELOAD_MS))]);
}

let used = false;
/** The editors of the page draw with the plugin's fonts from now on. */
export function usePluginFonts() {
  if (used) return;
  used = true;
  setFontRequester(requestFonts);
  installDocumentFonts({ onLoaded: onFontsLoaded, request: requestFonts });
}
