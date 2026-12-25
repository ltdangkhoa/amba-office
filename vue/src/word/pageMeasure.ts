/**
 * How wide the page takes text to be: as wide as the layout makes it. The layout kerns pairs only in runs whose
 * file asks for it, a canvas always does unless told otherwise. The list of a page does not say which runs those
 * are, but where their letters stand does.
 */
import { cssFont, kernedFont, runStandsAs, type DisplayList, type GlyphRunItem } from "amba-office-render";
import { wordFonts } from "./port";
import type { Measure } from "./pageText";

type Ctx = CanvasRenderingContext2D;
/** The canvases text is measured on, without pair kerning and with it. */
const canvases = new Map<boolean, Ctx | null>();

function ctxOf(kern: boolean): Ctx | null {
  if (typeof document === "undefined" || typeof navigator === "undefined" || /jsdom/i.test(navigator.userAgent)) return null;
  const known = canvases.get(kern);
  if (known !== undefined) return known;
  const canvas = document.createElement("canvas");
  const kerning = kern ? "normal" : "none";
  // WebKit has no `fontKerning` on a canvas: there the style of the element counts, and only in the document.
  Object.assign(canvas.style, { display: "none", fontKerning: kerning });
  document.body.append(canvas);
  const ctx = canvas.getContext("2d");
  if (ctx && "fontKerning" in (globalThis.CanvasRenderingContext2D?.prototype ?? {})) ctx.fontKerning = kerning;
  canvases.set(kern, ctx);
  return ctx;
}

/** The width of `text` in the CSS font `font`, with pair kerning or without; NaN without a canvas. WebKit remembers
 * a width by text and list of fonts, not by kerning: measured both ways in turn, about half the answers were those
 * of the other way until each had a list of its own (`kernedFont`). */
export function widthIn(text: string, font: string, kern: boolean): number {
  const ctx = ctxOf(kern);
  if (!ctx) return NaN;
  ctx.font = kernedFont(`${font}, "Noto Sans", sans-serif`, kern);
  return ctx.measureText(text).width;
}

/** Letters that are joined: the font a browser takes for them is often not the layout's, whose places then tell
 * nothing. They are drawn with all their font has, pairs too. */
const JOINED = /[\p{Script=Arabic}\p{Script=Syriac}]/u;
/** What `votes` puts before the font of `text`, and its name for all text of that kind. */
const kindOf = (text: string) => (JOINED.test(text) ? "joined " : "");

/** Runs that were judged, by font and text, with the places of their ends: a page laid out anew has most again. */
let judged = new Map<string, Map<string, { from: number; to: number; spacing: number; as: boolean | null }>>();
let count = 0;
/** So many are remembered. */
const LIMIT = 50_000;
/** For each font of a page, how many more of its runs are kerned than are not; "" is all of them. */
type Votes = Map<string, number>;
let votes = new WeakMap<DisplayList, Votes>();
// A face still loading is measured with another family.
wordFonts.onLoaded(() => {
  votes = new WeakMap();
  judged = new Map();
  count = 0;
});

/** Whether the layout kerned `run`; null where its places do not tell: no pair in it, or another font than the layout's. */
function laidKerned(run: GlyphRunItem, font: string, width: typeof widthIn): boolean | null {
  const [from, to, spacing] = [run.glyphs[0]?.x ?? 0, run.glyphs[run.glyphs.length - 1]?.x ?? 0, run.letterSpacing];
  const known = judged.get(font)?.get(run.text);
  if (known && known.from === from && known.to === to && known.spacing === spacing) return known.as;
  const [plain, kerned] = [false, true].map((kern) => runStandsAs(run, (text) => width(text, font, kern)));
  const as = plain === kerned ? null : !!kerned;
  if (count++ >= LIMIT) [judged, count] = [new Map(), 1];
  if (!judged.has(font)) judged.set(font, new Map());
  judged.get(font)!.set(run.text, { from, to, spacing, as });
  return as;
}

function votesOf(list: DisplayList, width: typeof widthIn): Votes {
  const known = votes.get(list);
  if (known) return known;
  const out: Votes = new Map();
  for (const item of list.items) {
    const own = item.kind === "glyphs" && list.fonts[item.font];
    if (!own) continue;
    const font = cssFont(own, item.size);
    const as = laidKerned(item, font, width);
    if (as === null) continue;
    const kind = kindOf(item.text);
    for (const key of [kind + font, kind]) out.set(key, (out.get(key) ?? 0) + (as ? 1 : -1));
  }
  votes.set(list, out);
  return out;
}

/** Whether `text` in `font` is kerned on `pages`: as the runs in that font are, else as the rest of their text,
 * else as a file that does not ask for it is laid out. Joined letters nobody can tell of are. */
function kernedOn(pages: Iterable<DisplayList>, text: string, font: string, width: typeof widthIn): boolean {
  const kind = kindOf(text);
  let [own, all] = [0, 0];
  for (const list of pages) {
    const v = votesOf(list, width);
    own += v.get(kind + font) ?? 0;
    all += v.get(kind) ?? 0;
  }
  return own || all ? (own || all) > 0 : !!kind;
}

/** Whether the painter kerns a run of `list`: as it was laid out, or as typed text in its font where that is not told. */
export function runKerning(list: DisplayList, width = widthIn): (run: GlyphRunItem) => boolean {
  return (run) => {
    const font = cssFont(list.fonts[run.font], run.size);
    return laidKerned(run, font, width) ?? kernedOn([list], run.text, font, width);
  };
}

/** The measure of the pages `lists` gives. A font without a pair on them goes by the rest of their text. */
export function pageMeasure(lists: () => Iterable<DisplayList>, width = widthIn): Measure {
  const kerned = (font: string, text: string) => kernedOn(lists(), text, font, width);
  return Object.assign((text: string, font: string) => width(text, font, kerned(font, text)), { kerned });
}
