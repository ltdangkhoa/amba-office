import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { decodeDisplayList, type DisplayList, type GlyphRunItem, type Item } from "./ambd.js";
import { drawRunText, glyphRunDrift, graphemes } from "./glyphRun.js";
import { decodedImageCount, loadDisplayListImages, MAX_LAYERS, paintDisplayList, type DecodedImage, type PaintOptions } from "./paint.js";

const golden = (name: string) =>
  decodeDisplayList(new Uint8Array(readFileSync(resolve(import.meta.dirname, "../../tests/fixtures", name))));

type M = [number, number, number, number, number, number];
interface Call {
  op: string;
  args: unknown[];
  /** Context state when the call was made. */
  m: M;
  depth: number;
  clips: number;
  fillStyle: string;
  strokeStyle: string;
  shadowBlur?: number;
  shadowOffsetX?: number;
  shadowOffsetY?: number;
  font: string;
  globalAlpha: number;
  letterSpacing?: string;
  lineWidth: number;
  lineCap: string;
  lineJoin: string;
  miterLimit: number;
  lineDashOffset: number;
  dash: number[];
}

const STATE = ["fillStyle", "strokeStyle", "font", "globalAlpha", "letterSpacing", "lineWidth", "lineCap", "lineJoin", "miterLimit", "lineDashOffset", "textAlign", "textBaseline", "shadowColor", "shadowBlur", "shadowOffsetX", "shadowOffsetY"] as const;

/**
 * A recording 2D context (jsdom has no canvas): tracks save/restore depth, the transform, the
 * number of clips in force and the style state, and records every call with that state.
 */
function recorder(name = "main", opts: { letterSpacing?: boolean } = {}, width = 800, height = 600) {
  const calls: Call[] = [];
  let depth = 0;
  let maxNegative = 0;
  const saved: Array<Record<string, unknown>> = [];
  const s: Record<string, unknown> = {
    m: [1, 0, 0, 1, 0, 0] as M,
    clips: 0,
    dash: [] as number[],
    fillStyle: "#000",
    strokeStyle: "#000",
    font: "10px sans-serif",
    globalAlpha: 1,
    lineWidth: 1,
    lineCap: "butt",
    lineJoin: "miter",
    miterLimit: 10,
    lineDashOffset: 0,
    textAlign: "start",
    textBaseline: "alphabetic",
  };
  if (opts.letterSpacing !== false) s.letterSpacing = "0px";
  const record = (op: string, args: unknown[]) =>
    calls.push({
      op,
      args,
      depth,
      m: [...(s.m as M)] as M,
      clips: s.clips as number,
      dash: [...(s.dash as number[])],
      ...(Object.fromEntries(STATE.filter((k) => k in s).map((k) => [k, s[k]])) as object),
    } as Call);
  const ctx: Record<string, unknown> = {
    canvas: { width, height, name },
    save() {
      saved.push({ ...s, m: [...(s.m as M)], dash: [...(s.dash as number[])] });
      depth++;
      record("save", []);
    },
    restore() {
      const prev = saved.pop();
      if (prev) Object.assign(s, prev);
      depth--;
      maxNegative = Math.min(maxNegative, depth);
      record("restore", []);
    },
    setTransform(...a: number[]) {
      s.m = a as M;
      record("setTransform", a);
    },
    transform(...a: number[]) {
      const o = s.m as M;
      s.m = [o[0] * a[0] + o[2] * a[1], o[1] * a[0] + o[3] * a[1], o[0] * a[2] + o[2] * a[3], o[1] * a[2] + o[3] * a[3], o[0] * a[4] + o[2] * a[5] + o[4], o[1] * a[4] + o[3] * a[5] + o[5]];
      record("transform", a);
    },
    clip(...a: unknown[]) {
      s.clips = (s.clips as number) + 1;
      record("clip", a);
    },
    setLineDash(d: number[]) {
      s.dash = [...d];
      record("setLineDash", [d]);
    },
    measureText: (t: string) => ({ width: [...t].length * 6 }),
  };
  for (const op of ["beginPath", "rect", "moveTo", "lineTo", "quadraticCurveTo", "bezierCurveTo", "closePath", "fill", "stroke", "fillRect", "strokeRect", "fillText", "drawImage", "clearRect"]) {
    ctx[op] = (...args: unknown[]) => record(op, args);
  }
  const proxy = new Proxy(ctx, {
    get: (t, k: string) => (k in t ? t[k] : s[k]),
    set: (t, k: string, v) => {
      if (k in t) t[k] = v;
      else s[k] = v;
      return true;
    },
    has: (t, k: string) => k in t || k in s,
  });
  return {
    ctx: proxy as unknown as CanvasRenderingContext2D,
    calls,
    get depth() {
      return depth;
    },
    get underflow() {
      return maxNegative < 0;
    },
    of: (op: string) => calls.filter((c) => c.op === op),
  };
}

function paint(list: DisplayList, opts: PaintOptions = {}, ctxOpts: { letterSpacing?: boolean } = {}) {
  const main = recorder("main", ctxOpts);
  const layers: Array<ReturnType<typeof recorder>> = [];
  const stats = paintDisplayList(main.ctx, list, {
    createLayer: (w, h) => {
      const l = recorder(`layer${layers.length}`, {}, w, h);
      expect(w <= 800 && h <= 600).toBe(true);
      layers.push(l);
      return l.ctx;
    },
    ...opts,
  });
  return { main, layers, stats };
}

const list = (items: Item[], extra: Partial<DisplayList> = {}): DisplayList => ({
  version: 1, width: 200, height: 200, fonts: [], images: [], items, regions: [], ...extra,
});

/** The list with each item in an opacity group drawn twice: one alone needs no layer. */
const twice = (l: DisplayList): DisplayList => {
  const open: string[] = [];
  const items = l.items.flatMap((item) => {
    if (item.kind === "pop") open.pop();
    else if (item.kind.startsWith("push")) open.push(item.kind);
    else if (open.includes("pushOpacity")) return [item, item];
    return [item];
  });
  return { ...l, items };
};

/** Applies the recorded transform to a point. */
const at = (c: Call, x: number, y: number) => [c.m[0] * x + c.m[2] * y + c.m[4], c.m[1] * x + c.m[3] * y + c.m[5]];

describe("paintDisplayList", () => {
  it("replays the v1 golden with balanced state, clips before draws, and the base transform", () => {
    const { main, layers, stats } = paint(twice(golden("display_v1.bin")), { scale: 1, dpr: 1, origin: { x: 10, y: 20 } });
    expect(main.depth).toBe(0);
    expect(main.underflow).toBe(false);
    expect(main.of("save").length).toBe(main.of("restore").length);
    expect(main.calls[1]).toMatchObject({ op: "setTransform", args: [1, 0, 0, 1, 10, 20] });
    // The page background, then the clip rect, then everything inside it is drawn clipped.
    const fills = main.of("fillRect");
    expect(fills[0]).toMatchObject({ args: [0, 0, 595, 842], fillStyle: "#FFFFFF", clips: 0 });
    const clipAt = main.calls.findIndex((c) => c.op === "clip");
    expect(main.calls.slice(clipAt - 2, clipAt).map((c) => c.op)).toEqual(["beginPath", "rect"]);
    expect(main.calls[clipAt - 1].args).toEqual([56, 56, 483, 730]);
    for (const t of main.of("fillText")) expect(t.clips).toBe(1);
    // The clip path of the image block, evenodd.
    expect(main.of("clip")[1].args).toEqual(["evenodd"]);
    // Images are skipped until decoded.
    expect(stats.imagesSkipped).toBe(2);
    expect(stats.layers).toBe(1);
    expect(layers).toHaveLength(1);
  });

  it("draws glyph runs with fillText in the CSS font at the run origin, letter spacing as ctx.letterSpacing", () => {
    const { main } = paint(golden("display_v1.bin"), { scale: 2 });
    const [title, mark] = main.of("fillText");
    expect(title).toMatchObject({ args: ["Báo cáo", 56, 80], font: '700 16px "Noto Sans"', fillStyle: "#1F4E79", letterSpacing: "0px" });
    expect(at(title, 56, 80)).toEqual([112, 160]);
    expect(mark).toMatchObject({ args: ["ệ", 56, 100], font: '400 11px "Noto Sans"', fillStyle: "#000000", letterSpacing: "0.5px" });
    // Restored after the run.
    expect(main.of("fillRect")[1].letterSpacing).toBe("0px");
  });

  it("ends a run's letter spacing on a context that reads \"\" and ignores it when set (Chromium)", () => {
    let spacing = "";
    const drawn: Array<[string, string]> = [];
    const ctx = {
      font: "",
      get letterSpacing() {
        return spacing;
      },
      set letterSpacing(v: string) {
        if (v !== "") spacing = v;
      },
      fillText: (text: string) => void drawn.push([text, spacing]),
      measureText: () => ({ width: 0 }),
    };
    const run = (text: string, letterSpacing: number): GlyphRunItem => ({ kind: "glyphs", font: 0, size: 10, color: 0x000000ff, x: 0, y: 0, letterSpacing, text, glyphs: [] });
    drawRunText(ctx, run("spaced", 0.25));
    drawRunText(ctx, run("plain", 0));
    expect(drawn).toEqual([["spaced", "0.25px"], ["plain", "0px"]]);
  });

  it("places graphemes itself when the context has no letterSpacing, and uses a custom font resolver", () => {
    const run: GlyphRunItem = { kind: "glyphs", font: 0, size: 10, color: 0x000000ff, x: 5, y: 9, letterSpacing: 1, text: "Tiếng", glyphs: [] };
    const font = { family: "Noto Sans", weight: 400, italic: true, syntheticBold: false, syntheticItalic: false, face: 0, wght: null };
    const { main } = paint(list([run], { fonts: [font] }), { resolveFont: (f, s) => `${f.italic ? "italic " : ""}${s}px X` }, { letterSpacing: false });
    const texts = main.of("fillText");
    // measureText is 6 px per code point: "Ti" + "ế" + ... ; pen = measure(prefix) + i·spacing.
    expect(texts.map((t) => t.args)).toEqual([["T", 5, 9], ["i", 12, 9], ["ế", 19, 9], ["n", 26, 9], ["g", 33, 9]]);
    expect(texts[0].font).toBe("italic 10px X");
  });

  it("maps transforms, dashes, caps and joins onto the context", () => {
    const { main, layers } = paint(twice(golden("display_v1.bin")));
    const t = main.of("transform");
    expect(t[0].args).toEqual([1, 0, 0, 1, 300, 400]);
    const stroke = main.of("stroke")[0];
    expect(stroke).toMatchObject({ lineWidth: 1.5, lineCap: "round", lineJoin: "bevel", dash: [4, 2], lineDashOffset: 1, strokeStyle: "#C0000080" });
    expect(at(stroke, -50, 30)).toEqual([250, 430]);
    expect(main.of("quadraticCurveTo")[0].args).toEqual([0, 60, 50, 30]);
    // The rect outline after the transform's pop is solid again, in page space.
    const outline = main.of("strokeRect")[0];
    expect(outline).toMatchObject({ args: [100, 500, 200, 100], dash: [], lineWidth: 0.5, lineCap: "butt", lineJoin: "miter" });
    expect(outline.m).toEqual([1, 0, 0, 1, 0, 0]);
    // The ellipse inside the opacity group went to the layer, with the transform in force.
    const curves = layers[0].of("bezierCurveTo");
    expect(curves).toHaveLength(8);
    const [, , , , , x, y] = main.of("drawImage")[0].args as number[];
    expect(layers[0].calls[0]).toMatchObject({ op: "setTransform", args: [1, 0, 0, 1, 300 - x, 400 - y] });
    expect(layers[0].of("fill")[0]).toMatchObject({ args: ["nonzero"], fillStyle: "#0070C0" });
    expect(main.of("bezierCurveTo")).toHaveLength(0);
  });

  it("composites an opacity group once, at its pop, in device space with its opacity", () => {
    const { main, layers } = paint(twice(golden("display_v1.bin")));
    const draws = main.of("drawImage");
    expect(draws).toHaveLength(1);
    expect(draws[0]).toMatchObject({ globalAlpha: 0.5, m: [1, 0, 0, 1, 0, 0], clips: 1 });
    expect((draws[0].args[0] as { name: string }).name).toBe("layer0");
    // No larger than the ellipse (80 × 40 around (300, 400)) with its margin.
    const [sx, sy, sw, sh, x, y, w, h] = draws[0].args.slice(1) as number[];
    expect([sx, sy, sw, sh]).toEqual([0, 0, w, h]);
    expect([x, y, w, h]).toEqual([257, 377, 86, 46]);
    // The stroke path after the group draws at full opacity on the main context.
    expect(main.of("stroke")[0].globalAlpha).toBe(1);
    expect(layers[0].depth).toBe(0);
  });

  it("falls back to per-item alpha past MAX_LAYERS nested groups, as raster.rs does", () => {
    const items: Item[] = [];
    for (let i = 0; i <= MAX_LAYERS; i++) items.push({ kind: "pushOpacity", opacity: 0.5 });
    items.push({ kind: "fillRect", rect: { x: 0, y: 0, w: 10, h: 10 }, color: 0xff0000ff });
    for (let i = 0; i <= MAX_LAYERS; i++) items.push({ kind: "pop" });
    const { main, layers, stats } = paint(twice(list(items)));
    expect(stats).toMatchObject({ layers: MAX_LAYERS, alphaGroups: 1 });
    const inner = layers[MAX_LAYERS - 1];
    expect(inner.of("fillRect")[0].globalAlpha).toBe(0.5);
    // Each layer composites into its parent once.
    for (let i = 0; i < MAX_LAYERS - 1; i++) expect(layers[i].of("drawImage")).toHaveLength(1);
    expect(main.of("drawImage")).toHaveLength(1);
    expect(main.depth).toBe(0);
    // Without layers at all, every group is an alpha group and alphas multiply.
    const flat = paint(list(items), { createLayer: () => null });
    expect(flat.stats).toMatchObject({ layers: 0, alphaGroups: MAX_LAYERS + 1 });
    expect(flat.main.of("fillRect")[0].globalAlpha).toBeCloseTo(0.5 ** (MAX_LAYERS + 1));
    expect(flat.main.depth).toBe(0);
  });

  it("makes no layer for a group of one shape, and one for thousands of groups of two", () => {
    const shape: Item = { kind: "fillRect", rect: { x: 10, y: 10, w: 20, h: 20 }, color: 0xff0000ff };
    const group = (...items: Item[]): Item[] => [{ kind: "pushOpacity", opacity: 0.5 }, ...items, { kind: "pop" }];
    const one = paint(list(group(shape)));
    expect(one.layers).toHaveLength(0);
    expect(one.main.of("fillRect")[0].globalAlpha).toBe(0.5);
    const many = paint(list(Array.from({ length: 5_000 }, () => group(shape, shape)).flat()));
    expect(many.stats.layers).toBe(5_000);
    expect(many.layers).toHaveLength(1);
    expect(many.main.of("drawImage")).toHaveLength(5_000);
    // Emptied before it is used again.
    expect(many.layers[0].of("clearRect")).toHaveLength(4_999);
    // A group beside the canvas.
    expect(paint(list(group({ ...shape, rect: { x: 2_000, y: 0, w: 5, h: 5 } } as Item, { ...shape, rect: { x: 2_010, y: 0, w: 5, h: 5 } } as Item))).layers).toHaveLength(0);
  });

  it("draws decoded images with the crop as source rectangle, decoding once per list", async () => {
    const l = golden("display_v1.bin");
    let decodes = 0;
    const bmp = { width: 200, height: 100, name: "bmp" } as unknown as DecodedImage;
    const decode = async (_: Uint8Array, mime: string) => {
      decodes++;
      expect(mime).toBe("image/jpeg");
      return bmp;
    };
    expect(decodedImageCount(l)).toBe(0);
    await Promise.all([loadDisplayListImages(l, decode), loadDisplayListImages(l, decode)]);
    expect(decodes).toBe(1);
    expect(decodedImageCount(l)).toBe(l.images.length);
    const { main, stats } = paint(l);
    expect(stats.imagesSkipped).toBe(0);
    const [cropped, whole] = main.of("drawImage").filter((c) => c.args[0] === bmp);
    expect(cropped.args.slice(1)).toEqual([50, 0, 100, 100, 100, 500, 200, 100]);
    expect(cropped.clips).toBe(2);
    expect(whole.args.slice(1)).toEqual([0, 0, 200, 100, 320, 500, 50, 25]);
    // A failed decode skips the image, like Rust.
    const other = golden("display_v1.bin");
    await loadDisplayListImages(other, () => Promise.reject(new Error("bad")));
    expect(paint(other).stats.imagesSkipped).toBe(2);
    expect(decodedImageCount(other)).toBe(0);
  });

  it("culls items outside the viewport, through transforms", () => {
    const l = golden("display_v1.bin");
    const all = paint(l).stats;
    const top = paint(l, { viewport: { x: 0, y: 0, w: 200, h: 120 } });
    expect(top.stats.culled).toBeGreaterThan(0);
    expect(top.stats.drawn + top.stats.culled + top.stats.imagesSkipped).toBe(all.drawn + all.imagesSkipped);
    expect(top.main.of("fillText")).toHaveLength(2);
    expect(top.main.of("fill")).toHaveLength(0); // the ellipse at (300, 400)
    expect(top.main.of("stroke")).toHaveLength(0);
    // State items are never culled: depth stays balanced.
    expect(top.main.depth).toBe(0);
    // A viewport around the transformed ellipse keeps it and drops the text.
    const mid = paint(l, { viewport: { x: 280, y: 390, w: 40, h: 20 } });
    expect(mid.main.of("fill").map((c) => c.globalAlpha)).toContain(0.5);
    expect(mid.main.of("fillText")).toHaveLength(0);
  });

  it("draws zero-width strokes as hairlines and skips negative fills like tiny-skia", () => {
    const stroke = { width: 0, cap: "butt", join: "miter", miterLimit: 10, dashOffset: 0, dash: [] } as const;
    const { main } = paint(
      list([
        { kind: "strokeRect", rect: { x: 0, y: 0, w: 5, h: 5 }, color: 0xff, stroke: { ...stroke, dash: [] } },
        { kind: "fillRect", rect: { x: 10, y: 0, w: -5, h: 5 }, color: 0xff },
      ]),
      { scale: 2, dpr: 2 },
    );
    expect(main.of("strokeRect")[0].lineWidth).toBe(0.25);
    expect(main.of("fillRect")).toHaveLength(0);
  });

  it("draws a shadow alone: the path far away, the offset and blur in device pixels", () => {
    const path = [
      { op: "moveTo", x: 10, y: 10 },
      { op: "lineTo", x: 50, y: 10 },
      { op: "lineTo", x: 50, y: 30 },
      { op: "close" },
    ] as const;
    const { main } = paint(
      list([
        { kind: "pushTransform", transform: { a: 0, b: 1, c: -1, d: 0, e: 100, f: 0 } },
        { kind: "shadow", color: 0x00000080, rule: "nonzero", dx: 4, dy: 3, blur: 5, path: [...path] },
        { kind: "pop" },
      ]),
      { scale: 2 },
    );
    const fill = main.of("fill")[0];
    // Device transform: scale 2 after a quarter turn; the offset turns and scales with it.
    expect(fill.shadowOffsetX! + fill.m[4] - 200).toBeCloseTo(-6);
    expect(fill.shadowOffsetY).toBeCloseTo(8);
    expect(fill.shadowBlur).toBeCloseTo(10);
    expect(fill.m[4]).toBeLessThan(-800);
    expect(fill.fillStyle).toBe("#000");
    expect(main.depth).toBe(0);
    // The shadow state lives inside its own save/restore.
    expect(main.of("save").length).toBe(main.of("restore").length);
  });

  it("measures per-grapheme drift between the engine's glyph pens and canvas text", () => {
    // Engine advances (points) of a 10 pt run, and a browser measurer whose advances differ.
    const engine: Record<string, number> = { T: 6.1, i: 2.6, "ế": 5.6, n: 5.9, g: 5.9 };
    const browser: Record<string, number> = { T: 6.0, i: 2.7, "ế": 5.6, n: 6.0, g: 5.9 };
    const pens = (adv: Record<string, number>, ls: number) => {
      let x = 0;
      return graphemes("Tiếng").map((g) => {
        const pen = x;
        x += adv[g] + ls;
        return { id: 1, x: pen, y: 0 };
      });
    };
    const measure = (adv: Record<string, number>) => (s: string) => graphemes(s).reduce((w, g) => w + adv[g], 0);
    for (const ls of [0, 0.5]) {
      const run = { text: "Tiếng", letterSpacing: ls, glyphs: pens(engine, ls) };
      // Same metrics: canvas pens land exactly on the engine's, letter spacing included.
      expect(glyphRunDrift(run, measure(engine))!.every((d) => Math.abs(d) < 1e-9)).toBe(true);
      // Different metrics: the drift accumulates the advance differences of earlier graphemes.
      const drift = glyphRunDrift(run, measure(browser))!;
      expect(drift.map((d) => +d.toFixed(3))).toEqual([0, -0.1, 0, 0, 0.1]);
    }
    // No one-to-one grapheme/glyph mapping (the golden "ệ" run has 2 glyphs): not measurable.
    const mark = golden("display_v1.bin").items.find((i): i is GlyphRunItem => i.kind === "glyphs" && i.text === "ệ")!;
    expect(glyphRunDrift(mark, measure(engine))).toBeNull();
  });
});
