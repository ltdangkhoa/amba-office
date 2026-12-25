/** A run is drawn with pair kerning or without, as the host says, where the canvas can be told. */
import { afterEach, describe, expect, it, vi } from "vitest";
import type { DisplayList, GlyphRunItem, Item } from "./ambd.js";
import { paintDisplayList, type PaintOptions } from "./paint.js";

const pairs = (t: string) => t.match(/[A-Z](?=[A-Z])/g)?.length ?? 0;
const width = (t: string, kern: boolean) => t.length * 10 - (kern ? 2 * pairs(t) : 0);
const told = new Map<GlyphRunItem, boolean>();
const run = (text: string, kern: boolean): GlyphRunItem => {
  const r: GlyphRunItem = { kind: "glyphs", font: 0, size: 10, color: 0xff, x: 0, y: 20, letterSpacing: 0, text, glyphs: [] };
  told.set(r, kern);
  return r;
};
const list = (...items: Item[]): DisplayList => ({ width: 100, height: 100, fonts: [{ family: "F", weight: 400, italic: false, syntheticBold: false, syntheticItalic: false, face: 0, wght: null }], images: [], items, regions: [] }) as unknown as DisplayList;

/** A canvas as WebKit has it (`style`, read when another font is set) or as Chromium does (`own`). */
function canvas(kind: "style" | "own" | "detached", drawn: [string, string][]) {
  const el = { width: 10, height: 10, isConnected: kind === "style", style: { fontKerning: "" }, remove: vi.fn() };
  let s = { font: "", kern: "normal", fontKerning: "auto" };
  const saved: (typeof s)[] = [];
  const fonts: string[] = [];
  const kerned = () => (kind === "own" ? s.fontKerning : s.kern) !== "none";
  const own: Record<string, unknown> = {
    canvas: el,
    save: () => saved.push({ ...s }),
    restore: () => (s = saved.pop()!),
    measureText: (t: string) => ({ width: width(t, kerned()) }),
    fillText: (t: string) => (fonts.push(s.font), drawn.push([t, kerned() ? "kerned" : "plain"])),
  };
  const ctx = new Proxy({} as Record<string, unknown>, {
    get: (_, k: string) => own[k] ?? (k in s ? s[k as keyof typeof s] : () => undefined),
    set: (_, k: string, v: string) => {
      if (k === "font" && v !== s.font) s = { ...s, font: v, kern: el.isConnected ? el.style.fontKerning || "normal" : "normal" };
      else if (k === "fontKerning") s = { ...s, fontKerning: v };
      return true;
    },
  });
  return { ctx: ctx as unknown as CanvasRenderingContext2D, el, fonts };
}

function paint(kind: "style" | "own" | "detached", l: DisplayList, opts: PaintOptions = {}) {
  if (kind === "own") vi.stubGlobal("CanvasRenderingContext2D", class { get fontKerning() { return ""; } });
  else vi.stubGlobal("CanvasRenderingContext2D", class {});
  const drawn: [string, string][] = [];
  const main = canvas(kind, drawn);
  const layers: ReturnType<typeof canvas>[] = [];
  paintDisplayList(main.ctx, l, { kerned: (r) => told.get(r)!, createLayer: () => (layers.push(canvas(kind, drawn)), layers[layers.length - 1].ctx), ...opts });
  return { drawn, layers, fonts: main.fonts };
}

describe("runs kerned or not", () => {
  afterEach(() => vi.unstubAllGlobals());

  const mixed = () => list(run("AVATAR", false), run("LTAV", true), run("AVA", false), run("plain", false));

  it.each(["style", "own"] as const)("draws each run as it is told (%s)", (kind) => {
    expect(paint(kind, mixed()).drawn.slice(0, 3)).toEqual([["AVATAR", "plain"], ["LTAV", "kerned"], ["AVA", "plain"]]);
  });
  it.each(["style", "own"] as const)("keeps to it when a clip ends and the canvas has its earlier font again (%s)", (kind) => {
    const clip: Item = { kind: "pushClipRect", rect: { x: 0, y: 0, w: 9, h: 9 } } as Item;
    const l = list(run("AVATAR", false), clip, run("LTAV", true), { kind: "pop" } as Item, run("AVA", false), clip, run("TAV", false), { kind: "pop" } as Item, run("AV", true));
    expect(paint(kind, l).drawn.map(([, k]) => k)).toEqual(["plain", "kerned", "plain", "plain", "kerned"]);
  });
  it.each(["style", "own"] as const)("holds in half-transparent text, too, and leaves no layer behind (%s)", (kind) => {
    const { drawn, layers } = paint(kind, list({ kind: "pushOpacity", opacity: 0.5 } as Item, run("AVATAR", false), { kind: "pop" } as Item, run("LTAV", true)));
    expect(drawn).toEqual([["AVATAR", "plain"], ["LTAV", "kerned"]]);
    expect(layers).toHaveLength(1);
    expect(layers[0].el.remove).toHaveBeenCalledTimes(kind === "style" ? 1 : 0);
  });
  it("gives text that is not kerned a list of fonts of its own, or WebKit draws it as it drew it kerned", () => {
    const { drawn, fonts } = paint("style", list(run("AVATAR", false), run("AVATAR", true)));
    expect(drawn).toEqual([["AVATAR", "plain"], ["AVATAR", "kerned"]]);
    expect(new Set(fonts).size).toBe(2);
  });
  it("changes nothing without the option, or on a canvas that cannot be told", () => {
    expect(paint("style", mixed(), { kerned: undefined }).drawn.every(([, k]) => k === "kerned")).toBe(true);
    expect(paint("detached", mixed()).drawn.every(([, k]) => k === "kerned")).toBe(true);
  });
});
