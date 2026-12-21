// Drawing links in the read-only GridViewer: a shape used as a navigation button shows a
// pointer, and a plain click fires `drawinglink` instead of selecting the cells under it.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fakeWorkbook, recordingContext } from "./canvasTestKit.testkit.js";
import { SheetGeometry } from "./geometry.js";
import { decodeCharts, type SheetDrawingJson, type SheetDrawingsJson } from "./sheetDrawings.js";
import { GridViewer, type GridDrawingLinkDetail } from "./viewer.js";

let frames: FrameRequestCallback[] = [];
const descriptors = ["clientWidth", "clientHeight"].map((p) => [p, Object.getOwnPropertyDescriptor(HTMLElement.prototype, p)] as const);

beforeEach(() => {
  frames = [];
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => frames.push(cb));
  vi.stubGlobal("cancelAnimationFrame", () => {});
  vi.stubGlobal("devicePixelRatio", 1);
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener: () => {}, removeEventListener: () => {} }));
  const isViewer = (el: HTMLElement) => el.classList.contains("amba-grid-viewer");
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get() { return isViewer(this) ? 640 : 0; } });
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get() { return isViewer(this) ? 400 : 0; } });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(function () {
    return recordingContext().ctx as unknown as CanvasRenderingContext2D;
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

/** An empty AMBD list of `w` × `h` points, base64. */
function emptyList(w: number, h: number): string {
  const b = new Uint8Array(32);
  const v = new DataView(b.buffer);
  b.set([65, 77, 66, 68]);
  v.setUint16(4, 1, true);
  v.setFloat32(8, w, true);
  v.setFloat32(12, h, true);
  return btoa(String.fromCharCode(...b));
}

const BUTTON_LINK = { location: "'TOTAL SUMMARY'!A1", place: { sheet: "TOTAL SUMMARY", cell: "A1" } };

function drawing(id: number, row: number, col: number, link?: SheetDrawingJson["link"]): SheetDrawingJson {
  const d: SheetDrawingJson = { id, name: `Shape ${id}`, kind: "shape", from: { row, col, dx: 0, dy: 0 }, to: null, width: 120, height: 40, native: true, anchor: id, ambd: emptyList(90, 30) };
  if (link) d.link = link;
  return d;
}

const SHEET = [{ name: "Start", cells: Array.from({ length: 40 }, (_, r) => ({ row: r, col: 0, value: `s${r}` })) }];
const DRAWINGS: SheetDrawingsJson = {
  sheetIndex: 0,
  drawings: [
    drawing(1, 2, 1, BUTTON_LINK),
    drawing(2, 8, 1, { url: "https://example.com/report", tooltip: "Open the report site" }),
    drawing(3, 12, 1),
    // A plain shape over the lower half of a linked one: the top one wins.
    drawing(4, 15, 1, { url: "https://example.com/under" }),
    drawing(5, 16, 1),
  ],
};

async function mount(opts: { drawingLinks?: boolean } = {}) {
  const wb = fakeWorkbook(SHEET);
  const layout = { ...wb.layout("Start"), sheetIndex: 0 };
  const container = document.createElement("div");
  document.body.appendChild(container);
  const viewer = new GridViewer(container, {
    layout,
    fetchTile: (rows, cols) => Promise.resolve(wb.tile("Start", rows[0], cols[0], rows[1] - rows[0], cols[1] - cols[0])),
    fetchDrawings: () => Promise.resolve(DRAWINGS),
    ...opts,
  });
  const links: GridDrawingLinkDetail[] = [];
  viewer.addEventListener("drawinglink", (e) => links.push((e as CustomEvent<GridDrawingLinkDetail>).detail));
  await settle();
  const geo = SheetGeometry.fromLayout(layout, true);
  /** The middle of a drawing at (row, col), view px (the canvas sits at 0, 0 in jsdom). */
  const over = (row: number, col: number, dy = 20): [number, number] => [geo.headerW + geo.cols.offset(col) + 60, geo.headerH + geo.rows.offset(row) + dy];
  return { viewer, links, over };
}

function mouse(el: HTMLElement, type: string, [x, y]: [number, number], extra: MouseEventInit = {}) {
  el.dispatchEvent(new MouseEvent(type, { clientX: x, clientY: y, button: 0, bubbles: true, cancelable: true, ...extra }));
}

function click(el: HTMLElement, at: [number, number], extra: MouseEventInit = {}) {
  mouse(el, "mousedown", at, extra);
  mouse(el, "mouseup", at, extra);
  mouse(el, "click", at, extra);
}

describe("GridViewer drawing links", () => {
  it("decodes the link of each drawing, and none for one without", () => {
    const charts = decodeCharts(DRAWINGS.drawings);
    expect(charts[0].link).toEqual(BUTTON_LINK);
    expect(charts[1].link?.url).toBe("https://example.com/report");
    expect(charts[2].link).toBeUndefined();
    // A link with neither a url nor a location is dropped.
    expect(decodeCharts([{ ...drawing(9, 0, 0), link: { tooltip: "x" } }])[0].link).toBeUndefined();
  });

  it("fires drawinglink on a plain click and selects no cells", async () => {
    const { viewer, links, over } = await mount();
    click(viewer.canvas, over(2, 1));
    expect(links).toHaveLength(1);
    expect(links[0].link).toEqual(BUTTON_LINK);
    expect(links[0].drawing.anchor).toBe(1);
    expect(viewer.getSelection().range).toBe("");
    click(viewer.canvas, over(8, 1));
    expect(links[1].link).toEqual({ url: "https://example.com/report", tooltip: "Open the report site" });
    viewer.destroy();
  });

  it("shows a pointer over a linked drawing only", async () => {
    const { viewer, over } = await mount();
    mouse(viewer.canvas, "mousemove", over(2, 1));
    expect(viewer.canvas.style.cursor).toBe("pointer");
    mouse(viewer.canvas, "mousemove", over(12, 1));
    expect(viewer.canvas.style.cursor).toBe("cell");
    mouse(viewer.canvas, "mousemove", over(2, 1), { metaKey: true });
    expect(viewer.canvas.style.cursor).toBe("cell");
    viewer.destroy();
  });

  it("selects cells as before on Ctrl/⌘ + click, on a drawing without a link, and on a plain shape above a link", async () => {
    const { viewer, links, over } = await mount();
    click(viewer.canvas, over(2, 1), { ctrlKey: true });
    expect(links).toHaveLength(0);
    expect(viewer.getSelection().range).not.toBe("");
    viewer.clearSelection();
    click(viewer.canvas, over(2, 1), { metaKey: true });
    expect(links).toHaveLength(0);
    click(viewer.canvas, over(12, 1));
    expect(links).toHaveLength(0);
    // Row 16 is covered by the plain shape 5 (on top) and the linked shape 4.
    click(viewer.canvas, over(16, 1, 5));
    expect(links).toHaveLength(0);
    click(viewer.canvas, over(15, 1, 5));
    expect(links.map((l) => l.drawing.anchor)).toEqual([4]);
    viewer.destroy();
  });

  it("needs the press and the click on the same drawing", async () => {
    const { viewer, links, over } = await mount();
    mouse(viewer.canvas, "mousedown", over(2, 1));
    mouse(viewer.canvas, "click", over(8, 1));
    expect(links).toHaveLength(0);
    viewer.destroy();
  });

  it("leaves drawings inert with drawingLinks: false", async () => {
    const { viewer, links, over } = await mount({ drawingLinks: false });
    mouse(viewer.canvas, "mousemove", over(2, 1));
    expect(viewer.canvas.style.cursor).toBe("cell");
    click(viewer.canvas, over(2, 1));
    expect(links).toHaveLength(0);
    expect(viewer.getSelection().range).not.toBe("");
    viewer.destroy();
  });
});
