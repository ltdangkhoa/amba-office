// GridViewer with worker decoding (X5 P4): the same frames as main-thread decoding, fallback,
// and decodes of blocks scrolled away dropped.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fakeWorkbook, recordingContext, texts, type DrawCall, type FakeSheet } from "./canvasTestKit.testkit.js";
import { FakeTileWorker } from "./tileWorker.testkit.js";
import { GridViewer, type GridViewerOptions, type Span } from "./viewer.js";

let frames: FrameRequestCallback[] = [];
let W = 640;
let H = 400;
let calls: DrawCall[] = [];
const descriptors = ["clientWidth", "clientHeight"].map((p) => [p, Object.getOwnPropertyDescriptor(HTMLElement.prototype, p)] as const);

beforeEach(() => {
  frames = [];
  W = 640;
  H = 400;
  calls = [];
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => frames.push(cb));
  vi.stubGlobal("cancelAnimationFrame", () => {});
  vi.stubGlobal("devicePixelRatio", 2);
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener: () => {}, removeEventListener: () => {} }));
  const isViewer = (el: HTMLElement) => el.classList.contains("amba-grid-viewer");
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get() { return isViewer(this) ? W : 0; } });
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get() { return isViewer(this) ? H : 0; } });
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

/** Runs timers (fetches, the fake worker) and frames until both are quiet. */
async function settle(): Promise<void> {
  let quiet = 0;
  for (let k = 0; k < 200 && quiet < 3; k++) {
    await new Promise((r) => setTimeout(r, 0));
    const f = frames.splice(0);
    quiet = f.length ? 0 : quiet + 1;
    for (const cb of f) cb(0);
  }
}

const SHEET: FakeSheet = {
  name: "S",
  styles: [{}, { bold: true, fill: 0xffff00ff, hAlign: "center" }, { italic: true, wrap: true, fontColor: 0xc00000ff }],
  layout: { merges: [{ firstRow: 4, firstCol: 0, lastRow: 4, lastCol: 2 }], frozen: { rows: 1, cols: 1, topLeft: [1, 1] } },
  cells: [
    { row: 0, col: 0, value: "Tên", style: 1 },
    { row: 0, col: 1, value: "Số", style: 1 },
    { row: 1, col: 0, value: "táo" },
    { row: 1, col: 1, value: 12, text: "12", color: 0xff0000ff },
    { row: 2, col: 0, value: "lê đỏ dài dài dài", style: 2 },
    { row: 2, col: 1, value: 7, text: "7", formula: "3+4" },
    { row: 3, col: 2, value: true },
    { row: 4, col: 0, value: "merged" },
    { row: 5, col: 1, value: 3, graphic: { kind: "dataBar", start: 0, end: 0.5, color: 0x638ec6ff } },
    { row: 6, col: 1, value: 1500, text: "1,500 ", pads: [{ at: 5, ch: ")" }] },
    { row: 7, col: 1, value: 9, text: "$9", fill: { at: 1, ch: " " } },
    { row: 70, col: 40, value: "far" },
    { row: 300, col: 3, value: "xa" },
  ],
};

function mount(over: Partial<GridViewerOptions>, sheet: FakeSheet = SHEET) {
  const wb = fakeWorkbook([sheet]);
  const fetchTile = vi.fn((rows: Span, cols: Span) => Promise.resolve(wb.tile(sheet.name, rows[0], cols[0], rows[1] - rows[0], cols[1] - cols[0])));
  const container = document.createElement("div");
  document.body.appendChild(container);
  const viewer = new GridViewer(container, { layout: wb.layout(sheet.name), fetchTile, ...over });
  const scroll = (top: number, left = 0) => {
    viewer.element.scrollTop = top;
    viewer.element.scrollLeft = left;
    viewer.element.dispatchEvent(new Event("scroll"));
  };
  return { viewer, scroll, fetchTile };
}

/** The draw calls of the last frame after each step. */
async function frames_(over: Partial<GridViewerOptions>): Promise<DrawCall[][]> {
  const { viewer, scroll } = mount(over);
  const out: DrawCall[][] = [];
  const snap = async () => {
    await settle();
    // Repaint once more so the recorded frame is a whole one with every tile in.
    calls.length = 0;
    viewer.refresh();
    await settle();
    out.push(JSON.parse(JSON.stringify(calls)) as DrawCall[]);
  };
  await snap();
  scroll(60 * 20, 30 * 64);
  await snap();
  viewer.setZoom(1.5);
  await snap();
  scroll(290 * 20, 0);
  await snap();
  viewer.select(1, 1, 3, 2);
  await viewer.find("xa");
  await snap();
  viewer.destroy();
  return out;
}

describe("GridViewer worker decoding (X5 P4)", () => {
  it("paints exactly the frames of main-thread decoding", async () => {
    const workers: FakeTileWorker[] = [];
    const main = await frames_({ tileWorker: false });
    const off = await frames_({
      tileWorker: () => {
        const w = new FakeTileWorker();
        workers.push(w);
        return w;
      },
    });
    expect(workers.length).toBe(1);
    expect(workers[0].jobs.length).toBeGreaterThan(3);
    expect(main.every((f) => f.length > 0)).toBe(true);
    expect(texts(main[0])).toEqual(expect.arrayContaining(["Tên", "táo", "12", "merged"]));
    expect(off).toEqual(main);
  });

  it("says where it decodes; without Worker (jsdom) the default is the main thread", async () => {
    expect(mount({}).viewer.tileDecoding()).toBe("main");
    expect(mount({ tileWorker: false }).viewer.tileDecoding()).toBe("main");
    const { viewer } = mount({ tileWorker: () => new FakeTileWorker() });
    expect(viewer.tileDecoding()).toBe("worker");
    await settle();
    expect(texts(calls)).toContain("Tên");
  });

  it("falls back to main-thread decoding when the worker fails to load, and still paints", async () => {
    const { viewer } = mount({ tileWorker: () => new FakeTileWorker({ failToLoad: true }) });
    await settle();
    expect(viewer.tileDecoding()).toBe("main");
    expect(texts(calls)).toEqual(expect.arrayContaining(["Tên", "táo"]));
  });

  it("aborts the decode of tiles scrolled away", async () => {
    W = 3000;
    H = 3000;
    const workers: FakeTileWorker[] = [];
    const signals: AbortSignal[] = [];
    // No frozen panes: every block of the first view leaves it.
    const wb = fakeWorkbook([{ ...SHEET, layout: {} }]);
    const pending: Array<() => void> = [];
    const container = document.createElement("div");
    document.body.appendChild(container);
    const viewer = new GridViewer(container, {
      layout: wb.layout("S"),
      fetchTile: (rows, cols, signal) => {
        signals.push(signal);
        return new Promise((res) => pending.push(() => res(wb.tile("S", rows[0], cols[0], rows[1] - rows[0], cols[1] - cols[0]))));
      },
      tileWorker: () => {
        const w = new FakeTileWorker();
        workers.push(w);
        return w;
      },
    });
    await settle();
    expect(pending.length).toBe(3);
    // The three fetches answer; their decodes wait for the one worker. Then the view moves.
    pending.splice(0).forEach((f) => f());
    for (let k = 0; k < 5; k++) await Promise.resolve();
    // One decode is in the worker, two wait in the pool's queue.
    expect(workers[0].jobs.length).toBe(1);
    viewer.element.scrollTop = 250 * 20;
    viewer.element.dispatchEvent(new Event("scroll"));
    frames.splice(0).forEach((cb) => cb(0));
    await settle();
    expect(signals.slice(0, 3).every((s) => s.aborted)).toBe(true);
    // The two queued decodes never reached the worker: one job per block fetched since.
    while (pending.length) {
      pending.splice(0).forEach((f) => f());
      await settle();
    }
    const fetchedSince = signals.length - 3;
    expect(fetchedSince).toBeGreaterThan(0);
    expect(workers[0].jobs.length).toBe(1 + fetchedSince);
    viewer.destroy();
    expect(workers[0].terminated).toBe(true);
  });
});
