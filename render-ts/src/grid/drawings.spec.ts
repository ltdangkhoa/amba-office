import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { rgbaToCss } from "../paint.js";
import { fakeWorkbook, recordingContext, type DrawCall, type FakeSheet } from "./canvasTestKit.testkit.js";
import { SheetGeometry } from "./geometry.js";
import type { SheetLayoutJson } from "./sheetLayout.js";
import type { SheetDrawingJson, SheetDrawingsJson } from "./sheetDrawings.js";
import { GridViewer } from "./viewer.js";

// ─── Harness (as viewer.spec.ts): jsdom has no layout, canvas or rAF queue ───

let frames: FrameRequestCallback[] = [];
let calls: DrawCall[] = [];
const descriptors = ["clientWidth", "clientHeight"].map((p) => [p, Object.getOwnPropertyDescriptor(HTMLElement.prototype, p)] as const);

beforeEach(() => {
  frames = [];
  calls = [];
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => frames.push(cb));
  vi.stubGlobal("cancelAnimationFrame", () => {});
  vi.stubGlobal("devicePixelRatio", 1);
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener: () => {}, removeEventListener: () => {} }));
  const isViewer = (el: HTMLElement) => el.classList.contains("amba-grid-viewer");
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get() { return isViewer(this) ? 640 : 0; } });
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get() { return isViewer(this) ? 400 : 0; } });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(function () {
    const rec = recordingContext();
    calls = rec.calls;
    return rec.ctx as unknown as CanvasRenderingContext2D;
  } as never);
});

afterEach(() => {
  for (const [p, d] of descriptors) if (d) Object.defineProperty(HTMLElement.prototype, p, d);
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  document.body.replaceChildren();
});

async function settle(): Promise<void> {
  for (let k = 0; k < 100; k++) {
    await new Promise((r) => setTimeout(r, 0));
    const f = frames.splice(0);
    if (f.length === 0) return;
    for (const cb of f) cb(0);
  }
}

// ─── AMBD: one filled rectangle over the whole drawing, in a colour per drawing ───

function ambd(wPt: number, hPt: number, color: number): Uint8Array {
  const b: number[] = [];
  const u8 = (...v: number[]) => b.push(...v);
  const u16 = (v: number) => u8(v & 0xff, (v >> 8) & 0xff);
  const u32 = (v: number) => {
    const a = new Uint8Array(4);
    new DataView(a.buffer).setUint32(0, v >>> 0, true);
    u8(...a);
  };
  const f32 = (...vs: number[]) => {
    for (const v of vs) {
      const a = new Uint8Array(4);
      new DataView(a.buffer).setFloat32(0, v, true);
      u8(...a);
    }
  };
  u8(65, 77, 66, 68);
  u16(1);
  u16(0);
  f32(wPt, hPt);
  u32(0); // strings
  u32(0); // fonts
  u32(0); // images
  u32(1); // items
  u8(1); // fillRect
  f32(0, 0, wPt, hPt);
  u32(color);
  return new Uint8Array(b);
}

const base64 = (bytes: Uint8Array) => btoa(String.fromCharCode(...bytes));

const RED = 0xcc0000ff;
const BLUE = 0x0000ccff;

function drawing(from: SheetDrawingJson["from"], width: number, height: number, color: number, asBase64 = true): SheetDrawingJson {
  const bytes = ambd(width * 0.75, height * 0.75, color);
  return { id: color, name: `d${color}`, kind: "chart", from, to: null, width, height, native: true, ambd: asBase64 ? base64(bytes) : bytes };
}

const cells = (tag: string, rows: number) => Array.from({ length: rows }, (_, r) => ({ row: r, col: 0, value: `${tag}${r}` }));
const SHEETS: FakeSheet[] = [
  { name: "Charts", cells: cells("a", 200) },
  { name: "Frozen", cells: cells("f", 200), layout: { frozen: { rows: 3, cols: 0 } } },
  { name: "Plain", cells: cells("p", 10) },
];
const DRAWINGS: Record<string, SheetDrawingsJson> = {
  Charts: { sheetIndex: 0, drawings: [drawing({ row: 2, col: 1, dx: 4, dy: 6 }, 100, 50, RED)], fonts: [] },
  // From row 1 (frozen) down past the freeze: drawn in both panes, each clipped.
  Frozen: { sheetIndex: 1, drawings: [drawing({ row: 1, col: 2, dx: 0, dy: 0 }, 80, 120, BLUE, false)] },
  Plain: { sheetIndex: 2, drawings: [] },
};

interface Pending {
  sheet: string;
  signal: AbortSignal;
  resolve(): void;
}

function mount(opts: { manual?: boolean; json?: boolean; bySheet?: boolean; first?: Partial<SheetLayoutJson> } = {}) {
  const wb = fakeWorkbook(SHEETS);
  let shown = "Charts";
  const pending: Pending[] = [];
  const fetchTile = vi.fn((rows: [number, number], cols: [number, number]) => Promise.resolve(wb.tile(shown, rows[0], cols[0], rows[1] - rows[0], cols[1] - cols[0])));
  const fetchDrawings = vi.fn((signal: AbortSignal, sheetIndex: number) => {
    // A host that answers from the sheet it shows now (its own state) or from `sheetIndex`.
    const sheet = opts.bySheet ? SHEETS[sheetIndex].name : shown;
    const answer = opts.json ? JSON.stringify(DRAWINGS[sheet]) : DRAWINGS[sheet];
    if (!opts.manual) return Promise.resolve(answer);
    return new Promise<SheetDrawingsJson | string>((res) => pending.push({ sheet, signal, resolve: () => res(answer) }));
  });
  const layout = (name: string, extra: Partial<SheetLayoutJson> = {}): SheetLayoutJson => ({
    ...wb.layout(name),
    sheetIndex: SHEETS.findIndex((s) => s.name === name),
    sheetNames: SHEETS.map((s) => s.name),
    ...extra,
  });
  const container = document.createElement("div");
  document.body.appendChild(container);
  const viewer = new GridViewer(container, { layout: layout("Charts", opts.first), fetchTile, fetchDrawings });
  const show = (name: string, extra: Partial<SheetLayoutJson> = {}) => {
    shown = name;
    viewer.reset(layout(name, extra));
  };
  /** A sheet switch the host's own state has not caught up with yet. */
  const showLate = (name: string) => viewer.reset(layout(name));
  const scroll = (top: number) => {
    viewer.element.scrollTop = top;
    viewer.element.dispatchEvent(new Event("scroll"));
  };
  const geo = (name: string) => SheetGeometry.fromLayout(layout(name), true);
  return { viewer, fetchDrawings, pending, show, showLate, scroll, geo, layout };
}

/** The transforms the display-list painter set before each fill of `color`, in the last frame. */
function placements(color: number): Array<{ k: number; x: number; y: number }> {
  const css = rgbaToCss(color);
  const out: Array<{ k: number; x: number; y: number }> = [];
  let last: number[] | null = null;
  // A frame starts with the grid's own transform (no translation).
  const isFrame = (c: DrawCall) => c.op === "setTransform" && (c.args as number[])[4] === 0 && (c.args as number[])[5] === 0;
  let start = 0;
  calls.forEach((c, i) => {
    if (isFrame(c)) start = i;
  });
  for (const c of calls.slice(start)) {
    if (c.op === "setTransform") last = c.args as number[];
    if (c.op === "fillRect" && c.fillStyle === css && last) out.push({ k: last[0], x: last[4], y: last[5] });
  }
  return out;
}

describe("GridViewer drawings (VIEWER-07F)", () => {
  it("paints a drawing above the cells at its anchor, from base64 or a JSON string", async () => {
    for (const json of [false, true]) {
      const { viewer, fetchDrawings, geo } = mount({ json });
      calls.length = 0;
      await settle();
      expect(fetchDrawings).toHaveBeenCalledTimes(1);
      const g = geo("Charts");
      const at = placements(RED);
      expect(at).toHaveLength(1);
      expect(at[0].k).toBeCloseTo(100 / 75);
      expect(at[0].x).toBeCloseTo(g.headerW + g.cols.offset(1) + 4);
      expect(at[0].y).toBeCloseTo(g.headerH + g.rows.offset(2) + 6);
      expect(viewer.lastStats?.charts).toBe(1);
      // Above the cells: in the last frame the drawing's fill comes after the cell text.
      const frame = calls.slice(calls.map((c) => c.op === "setTransform" && (c.args as number[])[4] === 0).lastIndexOf(true));
      const fill = frame.findIndex((c) => c.op === "fillRect" && c.fillStyle === rgbaToCss(RED));
      const text = frame.findIndex((c) => c.op === "fillText" && String(c.args[0]) === "a0");
      expect(text).toBeGreaterThan(0);
      expect(fill).toBeGreaterThan(text);
      viewer.destroy();
    }
  });

  it("scrolls with the sheet and follows the zoom", async () => {
    const { viewer, scroll, geo } = mount();
    await settle();
    const g = geo("Charts");
    const y0 = g.headerH + g.rows.offset(2) + 6;
    calls.length = 0;
    scroll(20);
    await settle();
    expect(placements(RED)[0].y).toBeCloseTo(y0 - 20);

    scroll(0);
    viewer.setZoom(2);
    calls.length = 0;
    await settle();
    const z = placements(RED)[0];
    expect(z.k).toBeCloseTo((100 / 75) * 2);
    expect(z.x).toBeCloseTo((g.headerW + g.cols.offset(1) + 4) * 2);
    expect(z.y).toBeCloseTo(y0 * 2);

    // Scrolled out of view: not painted.
    viewer.setZoom(1);
    scroll(2000);
    calls.length = 0;
    await settle();
    expect(placements(RED)).toHaveLength(0);
    expect(viewer.lastStats?.charts ?? 0).toBe(0);
  });

  it("respects frozen panes: the frozen part stays, the rest scrolls, each clipped to its pane", async () => {
    const { viewer, show, scroll, geo } = mount();
    await settle();
    show("Frozen");
    await settle();
    const g = geo("Frozen");
    const top = g.headerH + g.rows.offset(1);
    calls.length = 0;
    scroll(0);
    await settle();
    // Crosses the freeze: painted in the top pane and in the main pane.
    expect(viewer.lastStats?.charts).toBe(2);
    expect(placements(BLUE).map((p) => p.y)).toEqual([top, top].map((v) => expect.closeTo(v, 5)));
    const clips = calls.filter((c) => c.op === "rect").map((c) => c.args as number[]);
    expect(clips.some((r) => Math.abs(r[3] - g.frozenH) < 0.5)).toBe(true);

    scroll(40);
    calls.length = 0;
    await settle();
    const ys = placements(BLUE).map((p) => p.y).sort((a, b) => a - b);
    expect(ys).toHaveLength(2);
    // The main pane's copy moved up by the scroll; the frozen pane's did not.
    expect(ys[0]).toBeCloseTo(top - 40);
    expect(ys[1]).toBeCloseTo(top);
  });

  it("keeps drawings per sheet: switching back paints them at once with no fetch", async () => {
    const { fetchDrawings, show } = mount();
    await settle();
    calls.length = 0;
    show("Plain");
    await settle();
    expect(calls.length).toBeGreaterThan(0);
    expect(placements(RED)).toHaveLength(0);
    show("Frozen");
    await settle();
    expect(fetchDrawings).toHaveBeenCalledTimes(3);

    calls.length = 0;
    show("Charts");
    await settle();
    expect(fetchDrawings).toHaveBeenCalledTimes(3);
    expect(placements(RED)).toHaveLength(1);
    show("Frozen");
    await settle();
    expect(fetchDrawings).toHaveBeenCalledTimes(3);
    expect(placements(BLUE).length).toBeGreaterThan(0);
  });

  it("waits for the complete layout, and aborts a fetch when the sheet is switched away", async () => {
    const { viewer, fetchDrawings, pending, show, layout } = mount({ manual: true, first: { complete: false, rowsRead: 50 } });
    await settle();
    expect(fetchDrawings).not.toHaveBeenCalled();
    viewer.updateLayout(layout("Charts"));
    expect(fetchDrawings).toHaveBeenCalledTimes(1);
    show("Frozen");
    expect(pending[0].signal.aborted).toBe(true);
    pending[0].resolve();
    expect(fetchDrawings).toHaveBeenCalledTimes(2);
    pending[1].resolve();
    calls.length = 0;
    await settle();
    expect(placements(RED)).toHaveLength(0);
    expect(placements(BLUE).length).toBeGreaterThan(0);
    // The aborted sheet is fetched again when shown.
    show("Charts");
    expect(fetchDrawings).toHaveBeenCalledTimes(3);
  });

  it("passes the sheet each fetch is for, so a fast switch cannot answer with another sheet's", async () => {
    const { fetchDrawings, pending, showLate } = mount({ manual: true, bySheet: true });
    showLate("Frozen");
    showLate("Plain");
    showLate("Frozen");
    expect(fetchDrawings.mock.calls.map((c) => c[1])).toEqual([0, 1, 2, 1]);
    expect(pending.map((p) => p.signal.aborted)).toEqual([true, true, true, false]);
    // The host's own state still says Charts; the answer follows `sheetIndex`.
    pending[3].resolve();
    calls.length = 0;
    await settle();
    expect(placements(RED)).toHaveLength(0);
    expect(placements(BLUE).length).toBeGreaterThan(0);
  });

  it("reports a failed fetch and a drawing that does not decode", async () => {
    const wb = fakeWorkbook(SHEETS);
    const container = document.createElement("div");
    document.body.appendChild(container);
    const bad = { ...drawing({ row: 0, col: 0, dx: 0, dy: 0 }, 10, 10, RED), ambd: base64(new Uint8Array([1, 2, 3])) };
    const answers: Array<() => Promise<SheetDrawingsJson>> = [
      () => Promise.reject(new Error("ipc down")),
      () => Promise.resolve({ drawings: [bad, drawing({ row: 0, col: 0, dx: 0, dy: 0 }, 10, 10, BLUE)] }),
    ];
    const viewer = new GridViewer(container, {
      layout: { ...wb.layout("Charts"), sheetIndex: 0 },
      fetchTile: (r, c) => Promise.resolve(wb.tile("Charts", r[0], c[0], r[1] - r[0], c[1] - c[0])),
      fetchDrawings: () => answers.shift()!(),
    });
    const errors: unknown[] = [];
    viewer.addEventListener("drawingerror", (e) => errors.push((e as CustomEvent).detail));
    await settle();
    expect(errors).toHaveLength(1);
    viewer.updateLayout({ ...wb.layout("Charts"), sheetIndex: 0 }, { refetch: true });
    await settle();
    expect(errors).toHaveLength(2);
    expect((errors[1] as { drawing?: SheetDrawingJson }).drawing?.name).toBe(bad.name);
    expect(viewer.lastStats?.charts).toBe(1);
  });
});
