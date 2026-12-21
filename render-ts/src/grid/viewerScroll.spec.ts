// GridViewer scroll scale (X5 P4): a spacer capped at GRID_MAX_SCROLL_PX, row 1,048,576
// reachable at 200 % with tall rows, exact positions at both ends.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fakeWorkbook, recordingContext, texts, type DrawCall, type FakeSheet } from "./canvasTestKit.testkit.js";
import { GRID_MAX_SCROLL_PX } from "./scrollScale.js";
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

describe("GridViewer scroll scale (X5 P4)", () => {
  /** jsdom keeps any scroll position: round and clamp it like a browser does. */
  function browserScroll(el: HTMLElement) {
    const spacer = el.firstElementChild as HTMLElement;
    let top = 0;
    let left = 0;
    Object.defineProperty(el, "scrollTop", {
      configurable: true,
      get: () => top,
      set: (v: number) => (top = Math.round(Math.min(Math.max(0, parseFloat(spacer.style.height) - H), Math.max(0, v)))),
    });
    Object.defineProperty(el, "scrollLeft", {
      configurable: true,
      get: () => left,
      set: (v: number) => (left = Math.round(Math.min(Math.max(0, parseFloat(spacer.style.width) - W), Math.max(0, v)))),
    });
  }

  const BIG: FakeSheet = {
    name: "Big",
    // Tall rows (40 pt ≈ 53 px) over most of the sheet, a hidden run, the last row used.
    layout: {
      rows: [
        { first: 10, last: 900_000, size: 53, hidden: false },
        { first: 900_001, last: 999_000, size: 0, hidden: true },
      ],
    },
    cells: [
      { row: 0, col: 0, value: "top" },
      { row: 500_000, col: 1, value: "middle" },
      { row: 1_048_575, col: 0, value: "last row" },
    ],
  };

  it("keeps the spacer under the cap and reaches row 1,048,576 at 200 % zoom with tall rows", async () => {
    const { viewer } = mount({ tileWorker: false, zoom: 2 }, BIG);
    browserScroll(viewer.element);
    await settle();
    const spacer = viewer.element.firstElementChild as HTMLElement;
    expect(parseFloat(spacer.style.height)).toBe(GRID_MAX_SCROLL_PX);
    expect(viewer.canvas.getAttribute("aria-rowcount")).toBe("1048576");

    viewer.scrollToCell(1_048_575, 0);
    await settle();
    expect(texts(calls)).toContain("last row");
    expect(texts(calls)).toContain("1048576");

    viewer.scrollToCell(500_000, 1);
    await settle();
    expect(texts(calls)).toContain("middle");

    viewer.scrollToCell(0, 0);
    await settle();
    expect(viewer.element.scrollTop).toBe(0);
    expect(texts(calls)).toContain("top");
  });

  it("round-trips exact positions at both ends and within 1 px in between", async () => {
    const { viewer, scroll } = mount({ tileWorker: false, zoom: 2 }, BIG);
    browserScroll(viewer.element);
    await settle();
    const v = viewer as unknown as { view: { scrollTop: number; height: number }; base: { contentHeight: number } };
    const el = viewer.element;
    // Bottom: the last scroll pixel shows exactly the end of the sheet.
    scroll(1e12);
    await settle();
    expect(el.scrollTop).toBe(GRID_MAX_SCROLL_PX - H);
    expect(v.view.scrollTop + v.view.height).toBeCloseTo(v.base.contentHeight, 6);
    // Top.
    scroll(0);
    await settle();
    expect(v.view.scrollTop).toBe(0);
    // A zoom keeps the top-left cell, there and back, within a pixel.
    viewer.scrollToCell(700_123, 0);
    await settle();
    const before = v.view.scrollTop;
    viewer.setZoom(1);
    await settle();
    viewer.setZoom(2);
    await settle();
    expect(Math.abs(v.view.scrollTop - before)).toBeLessThanOrEqual(1);
    // A user scroll in the middle maps linearly (a scroll pixel is `factor` content pixels).
    scroll(8_000_000);
    await settle();
    const mid = v.view.scrollTop * 2;
    expect(Math.abs(mid / 8_000_000 - (v.base.contentHeight * 2 - H) / (GRID_MAX_SCROLL_PX - H))).toBeLessThan(1e-9);
  });

  it("keeps small sheets unscaled (spacer = content)", async () => {
    const { viewer } = mount({ tileWorker: false });
    await settle();
    const spacer = viewer.element.firstElementChild as HTMLElement;
    expect(parseFloat(spacer.style.height)).toBeLessThan(GRID_MAX_SCROLL_PX);
    viewer.scrollToCell(200, 0);
    await settle();
    expect(viewer.element.scrollTop).toBeGreaterThan(180 * 20);
  });
});
