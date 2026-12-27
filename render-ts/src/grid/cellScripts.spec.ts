// Cell text of every script, and cell text made to be costly: which pieces are drawn, how many calls
// that takes and how many characters are measured for it (counted, not timed).
import { describe, expect, it } from "vitest";
import { fakeWorkbook, recordingContext, type DrawCall } from "./canvasTestKit.testkit.js";
import { baseDirection, clusters, pieces, snappedRuns, snappedWidth } from "./cellFit.js";
import { tileCellSource } from "./cellSource.js";
import { SheetGeometry } from "./geometry.js";
import { LIGHT_PALETTE } from "./paintCells.js";
import { paintFrame } from "./paintGrid.js";
import { decodeTile, type TileStyle } from "./tileCodec.js";
import { expandFill, fontFor, hashes, MAX_FILL, MeasureCache, wrapLines, type Measurer } from "./textLayout.js";

const JOINING = /[\u0600-\u06FF\u0900-\u0DFF]/;
const BARE = /[\p{M}\u200B-\u200F\uFE0F]/u;
/** Letters of a joining script are 5 px beside another one and 9 px alone; Latin 7.3 px, Chinese 16 px. */
function drawnWidth(text: string): number {
  const cs = [...text];
  let w = 0;
  cs.forEach((c, i) => {
    if (BARE.test(c)) return;
    if (JOINING.test(c)) w += JOINING.test(cs[i - 1] ?? "") || JOINING.test(cs[i + 1] ?? "") ? 5 : 9;
    else w += c === "." ? 0.4 : c >= "\u3000" ? 16 : 7.3;
  });
  return w;
}

interface Shot {
  text: string;
  style?: Partial<TileStyle>;
  fill?: { at: number; ch: string };
  pads?: Array<{ at: number; ch: string }>;
  value?: number | string;
  /** Columns of 100 px the cell is merged over. */
  over?: number;
  scrollLeft?: number;
  dpr?: number;
  rowPt?: number;
}

const COLS = 400;

/** Paints A1 of a sheet and counts what that took. */
function shoot(o: Shot) {
  const rec = recordingContext();
  const ctx = rec.ctx as typeof rec.ctx & { direction: string };
  let measured = 0;
  ctx.measureText = (t: string) => {
    measured += t.length;
    return { width: drawnWidth(t) } as TextMetrics;
  };
  const directions: string[] = [];
  const fillText = ctx.fillText;
  const name = "Shown";
  ctx.fillText = (...a: Parameters<typeof fillText>) => {
    if (ctx.font.includes(name)) directions.push(ctx.direction);
    fillText(...a);
  };
  const wb = fakeWorkbook([
    {
      name: "S",
      layout: {
        defaultColWidthPx: 100,
        lastCol: COLS - 1,
        merges: o.over ? [{ firstRow: 0, firstCol: 0, lastRow: 0, lastCol: o.over - 1 }] : [],
        rows: [{ first: 0, last: 0, size: o.rowPt ?? 15, hidden: false }],
      } as never,
      cells: [{ row: 0, col: 0, value: o.value ?? o.text, text: o.text, style: 1, ...(o.fill ? { fill: o.fill } : {}), ...(o.pads ? { pads: o.pads } : {}) }],
      styles: [{}, { fontName: name, fontSize: 11, ...o.style }],
    },
  ]);
  const geo = SheetGeometry.fromLayout(wb.layout("S"));
  const tile = decodeTile(wb.tile("S", 0, 0, 10, COLS));
  const measure = new MeasureCache(ctx, 50_000, true);
  measure.setDpr(o.dpr ?? 1);
  const paint = () => {
    rec.calls.length = directions.length = measured = 0;
    const stats = paintFrame(ctx, { geo, view: { width: 800, height: 300, scrollLeft: o.scrollLeft ?? 0, scrollTop: 0 }, dpr: o.dpr ?? 1, source: tileCellSource((r, c) => (r < 10 && c < COLS ? tile : undefined), COLS), measure, palette: LIGHT_PALETTE });
    const calls = rec.calls.filter((c): c is DrawCall => c.op === "fillText" && String(c.font).includes(name));
    return { calls, drawn: calls.map((c) => String(c.args[0])), chars: calls.reduce((n, c) => n + String(c.args[0]).length, 0), measured, directions: [...directions], stats };
  };
  return { ...paint(), again: paint, geo, measure };
}

const FONT = fontFor({ fontName: "Shown", fontSize: 11, bold: false, italic: false });
const ARABIC = "\u0645\u0631\u062D\u0628\u0627 \u0628\u0627\u0644\u0639\u0627\u0644\u0645";
const HEBREW = "\u05E9\u05DC\u05D5\u05DD \u05E2\u05D5\u05DC\u05DD";
const HINDI = "\u0915\u094D\u0937\u0947\u0924\u094D\u0930";
const THAI = "\u0E19\u0E49\u0E33\u0E15\u0E33";
const CODER = "\u{1F469}\u{1F3FD}\u200D\u{1F4BB}";

describe("cell text of every script", () => {
  it("a cluster is what a reader takes for one character", () => {
    expect(clusters(`a${CODER}b`)).toEqual(["a", CODER, "b"]);
    expect(clusters("\u{1F1FB}\u{1F1F3}\u{1F1EF}\u{1F1F5}")).toEqual(["\u{1F1FB}\u{1F1F3}", "\u{1F1EF}\u{1F1F5}"]);
    expect(clusters("\u0E19\u0E49\u0E33")).toEqual(["\u0E19\u0E49\u0E33"]);
    expect(clusters("Tie\u0302\u0301ng")).toEqual(["T", "i", "e\u0302\u0301", "n", "g"]);
  });

  it("a stretch of a shaped script is one piece, a line with right-to-left letters too", () => {
    expect(pieces(`a ${HINDI} b`)).toEqual(["a", " ", HINDI, " ", "b"]);
    expect(pieces(THAI)).toEqual([THAI]);
    for (const line of [ARABIC, HEBREW, `Total ${ARABIC} 12`]) expect(pieces(line)).toEqual([line]);
    expect(pieces("Ti\u1EBFng 1.234")).toEqual([..."Ti\u1EBFng 1.234"]);
    expect([ARABIC, `12 ${HEBREW} abc`, `abc ${HEBREW}`, "12"].map(baseDirection)).toEqual(["rtl", "ltr", "ltr", "ltr"]);
  });

  const SAR = "\u0631.\u0633";
  it.each([
    [`1,234.50 ${SAR}`, "ltr"],
    [`${SAR} 1,234.50`, "rtl"],
    [`  ${SAR} 1,234.50`, "rtl"],
    [`(${SAR})`, "ltr"],
    ["\u200F1,234.50", "rtl"],
    [`\u200E${SAR} 1,234.50`, "ltr"],
    ["\u0661\u0662", "ltr"],
    ["\u{1E900}\u{1E901}", "rtl"],
    ["", "ltr"],
  ])("the first character that is not a blank gives the reading order: %j is %s", (text, dir) => {
    expect(baseDirection(text)).toBe(dir);
    if (text) expect(new Set(shoot({ text, over: 4 }).directions)).toEqual(new Set([dir]));
  });

  it("all lines of a wrapped cell, and the parts beside a fill, follow the cell's direction", () => {
    const wrapped = shoot({ text: `${ARABIC} (abc) 12.`, style: { wrap: true }, rowPt: 90 });
    expect(wrapped.drawn.length).toBeGreaterThan(1);
    expect(new Set(wrapped.directions)).toEqual(new Set(["rtl"]));
    const shot = (text: string, at: number) => {
      const s = shoot({ text, value: 12, over: 3, fill: { at, ch: " " } });
      return s.calls.filter((c) => String(c.args[0]).trim()).sort((a, b) => Number(a.args[1]) - Number(b.args[1])).map((c) => String(c.args[0]).trim());
    };
    expect(shot(`${SAR} 12`, 3)).toEqual(["12", SAR]);
    const ltr = shot(`12 ${SAR}`, 2);
    expect(ltr[ltr.length - 1]).toBe(SAR);
  });

  it.each([["Arabic", ARABIC, "rtl"], ["Hebrew", HEBREW, "rtl"], ["mixed", `Total: ${ARABIC} (12)`, "ltr"]])("%s is drawn by one call in its own direction", (_n, text, dir) => {
    const { drawn, directions } = shoot({ text, over: 4 });
    expect(drawn).toEqual([text]);
    expect(directions).toEqual([dir]);
  });

  it("no call begins or ends inside a stretch or an emoji", () => {
    for (const text of [`x ${HINDI} y ${HINDI}`, `${THAI} ${THAI} abc`, `ab${CODER}${CODER}cd`]) {
      const { drawn } = shoot({ text, over: 6 });
      expect(drawn.join("")).toBe(text);
      const ends = new Set([0]);
      let at = 0;
      for (const p of pieces(text)) ends.add((at += p.length));
      at = 0;
      for (const d of drawn) expect(ends.has((at += d.length))).toBe(true);
    }
  });

  it("widths are of what is drawn: right-aligned and underlined Arabic ends at the cell's edge", () => {
    const { calls, geo, measure, again } = shoot({ text: ARABIC, over: 4, style: { hAlign: "right", underline: "single" } });
    expect(measure.width(FONT, ARABIC)).toBe(Math.round(drawnWidth(ARABIC)));
    expect(Number(calls[0].args[1])).toBe(geo.headerW + 400 - 3 - Math.round(drawnWidth(ARABIC)));
    expect(again().stats.texts).toBe(1);
  });

  it("wrapped lines are as wide as they are drawn and never cut a cluster", () => {
    const m = shoot({ text: "x" }).measure;
    for (const word of [ARABIC, HINDI + " ", THAI, `a${CODER}`]) {
      const text = word.repeat(12);
      const lines = wrapLines(m, FONT, text, 60);
      expect(lines.length).toBeGreaterThan(2);
      expect(lines.join("").replace(/ /g, "")).toBe(text.replace(/ /g, ""));
      const whole = new Set(clusters(text));
      for (const l of lines) {
        expect(m.width(FONT, l)).toBeLessThanOrEqual(60);
        for (const c of clusters(l)) expect(whole.has(c)).toBe(true);
      }
    }
  });

  it("a shaped word longer than the line is cut where the line is full", () => {
    const m = shoot({ text: "x" }).measure;
    const lines = wrapLines(m, FONT, "\u0915".repeat(25), 50);
    expect(lines.map((l) => l.length)).toEqual([10, 10, 5]);
  });

  it("stacked text keeps an emoji and a letter with its marks in one place", () => {
    const { drawn } = shoot({ text: `e\u0302${CODER}z`, style: { rotation: 255 }, rowPt: 100 });
    expect(drawn).toEqual(["e\u0302", CODER, "z"]);
  });

  it("an amount with an Arabic currency and blanks at its ends is drawn in parts as wide as their places", () => {
    const sum = "1,234 \u0631.\u0633";
    const { drawn, calls } = shoot({ text: ` ${sum} `, value: 1234, over: 3, pads: [{ at: 0, ch: "-" }, { at: sum.length + 1, ch: ")" }], style: { hAlign: "right" } });
    expect(drawn).toEqual([sum]);
    expect(Number(calls[0].args[1]) + Math.round(drawnWidth(sum)) + 7).toBeCloseTo(shoot({ text: "x" }).geo.headerW + 300 - 3, 6);
  });
});

describe("cell text that is costly to draw", () => {
  const LONG = 32_767;

  it("Latin and Vietnamese keep their runs", () => {
    // The rule before long runs were cut short: the whole run measured with each cluster.
    const plain = (text: string, dpr: number) => {
      const out: Array<[string, number]> = [];
      let [run, runX, snapped] = ["", 0, 0];
      for (const c of text.match(/\P{M}\p{M}*|\p{M}+/gu) ?? []) {
        const a = drawnWidth(c);
        if (run && Math.abs(runX + drawnWidth(run + c) - a - snapped) > 0.5 / dpr) {
          out.push([run, runX]);
          [run, runX] = ["", snapped];
        }
        run += c;
        snapped += Math.round(a * dpr) / dpr;
      }
      return run ? [...out, [run, runX] as [string, number]] : out;
    };
    for (const text of ["Doanh thu thu\u1EA7n n\u0103m nay 1.234.567,89", "Tie\u0302\u0301ng Vie\u0323\u0302t", "abc ".repeat(200)]) {
      for (const dpr of [1, 1.25, 2]) expect(snappedRuns(drawnWidth, text, 0.5 / dpr, dpr, drawnWidth)).toEqual(plain(text, dpr));
    }
  });

  it("the runs of a long text take work that grows with the text", () => {
    let measured = 0;
    const whole = (t: string) => ((measured += t.length), drawnWidth(t));
    const text = "\u4E2D".repeat(LONG);
    const runs = snappedRuns(drawnWidth, text, 0.5, 1, whole);
    expect(runs.map((r) => r[0]).join("")).toBe(text);
    expect(measured).toBeLessThan(LONG * 200);
    expect(snappedWidth(drawnWidth, text)).toBe(LONG * 16);
  });

  it.each(["left", "right", "center"] as const)("of a long line aligned %s only what can be seen is measured and drawn", (hAlign) => {
    const s = shoot({ text: "\u4E2D\u6587".repeat(LONG / 2), over: 300, scrollLeft: 9000, style: { hAlign } });
    expect(s.chars).toBeGreaterThan(40);
    expect(s.chars).toBeLessThanOrEqual(3 * 1024);
    expect(s.measured).toBeLessThan(1_000_000);
    // In place: every call at a multiple of a letter's width from the line's start, over the whole view.
    const xs = s.calls.map((c) => Number(c.args[1]));
    expect(Math.min(...xs)).toBeLessThanOrEqual(s.geo.headerW);
    const last = s.calls[s.calls.length - 1];
    expect(Number(last.args[1]) + String(last.args[0]).length * 16).toBeGreaterThanOrEqual(800);
    expect(s.again().measured).toBe(0);
  });

  it("wrapping a very wide cell measures each word once, and draws the lines that can be seen", () => {
    const s = shoot({ text: "chu\u0303 dai ".repeat(3200), over: 390, style: { wrap: true } });
    expect(s.measured).toBeLessThan(1_000_000);
    expect(s.measure.size).toBeLessThan(5_000);
    const tall = shoot({ text: "\u4E2D".repeat(LONG), style: { wrap: true, vAlign: "top" } });
    expect(tall.measured).toBeLessThan(100_000);
    expect(tall.calls.length).toBeLessThan(10);
  });

  it("wrapping by whole widths grows with the text too", () => {
    let measured = 0;
    const m: Measurer = { width: (_f, t) => ((measured += t.length), t.length * 7) };
    expect(wrapLines(m, "f", "word ".repeat(6000), 1e9)).toEqual(["word ".repeat(6000).trimEnd()]);
    expect(wrapLines(m, "f", "x".repeat(LONG), 1e5).map((l) => l.length)).toEqual([14285, 14285, 4197]);
    expect(measured).toBeLessThan(6_000_000);
  });

  it.each([
    ["a cell aligned fill", { text: "ab", style: { hAlign: "fill" } as Partial<TileStyle> }, 14],
    ["a *x format", { text: "1", value: 1, fill: { at: 0, ch: "-" }, style: { hAlign: "left" } as Partial<TileStyle> }, 7],
  ])("%s over many columns repeats where it can be seen, in place while scrolling", (_n, o, step) => {
    const at = (scrollLeft: number) => shoot({ ...o, over: 390, scrollLeft });
    const a = at(20_000);
    expect(a.chars).toBeLessThan(2000);
    expect(a.measured).toBeLessThan(200_000);
    const cover = (s: ReturnType<typeof at>, scroll: number) => {
      // One call may hold many copies; each glyph's place, against the first copy's.
      const x0 = s.geo.headerW + 2 - scroll;
      for (const c of s.calls) {
        const off = Number(c.args[1]) - x0;
        expect(Math.abs(off / 7 - Math.round(off / 7))).toBeLessThan(1e-6);
      }
      const last = s.calls[s.calls.length - 1];
      expect(Number(s.calls[0].args[1])).toBeLessThanOrEqual(s.geo.headerW);
      expect(Number(last.args[1]) + drawnWidth(String(last.args[0]))).toBeGreaterThanOrEqual(800);
    };
    cover(a, 20_000);
    const b = at(20_005);
    cover(b, 20_005);
    const phase = (s: ReturnType<typeof at>, scroll: number) => (((Number(s.calls[0].args[1]) + scroll) % step) + step) % step;
    expect(phase(b, 20_005)).toBeCloseTo(phase(a, 20_000), 6);
  });

  it("a fill whose snapped width is 0 repeats by its real width; without any width it does not repeat", () => {
    // "." is 0.4 px here: 0 on the pixel grid.
    const dots = shoot({ text: ".", over: 390, style: { hAlign: "fill" } });
    expect(dots.chars).toBeGreaterThan(1900);
    expect(dots.chars).toBeLessThan(4000);
    for (const text of ["\u200B", "\u200B\u200B"]) expect(shoot({ text, over: 390, style: { hAlign: "fill" } }).chars).toBeLessThanOrEqual(2);
    expect(shoot({ text: "1", value: 1, fill: { at: 0, ch: "\u200B" }, over: 390 }).chars).toBe(1);
  });

  it("expandFill and hashes have a ceiling and find the count by division", () => {
    let calls = 0;
    const m: Measurer = { width: (_f, t) => (calls++, t.length * 7) };
    expect(expandFill(m, "f", "1", { at: 0, ch: "-" }, 1e9).length).toBe(MAX_FILL + 1);
    // Copies wider side by side than alone: a few steps, not one per copy.
    const wide: Measurer = { width: (_f, t) => (calls++, t.length * (t.length > 10 ? 9 : 7)) };
    const t = expandFill(wide, "f", "1", { at: 0, ch: "-" }, 70_000);
    expect(t.length * 9).toBeLessThanOrEqual(70_000);
    expect(t.length * 9).toBeGreaterThan(69_900);
    expect(calls).toBeLessThan(40);
    expect(hashes(m, "f", 1e9).length).toBe(MAX_FILL);
  });
});
