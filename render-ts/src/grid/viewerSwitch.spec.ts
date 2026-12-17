import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fakeWorkbook, recordingContext, texts, type DrawCall, type FakeSheet } from "./canvasTestKit.testkit.js";
import { GRID_SWITCH_HOLD_MS, GridViewer, TILE_ROWS, type Span } from "./viewer.js";
import type { SheetLayoutJson } from "./sheetLayout.js";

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
  vi.useRealTimers();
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

const cells = (tag: string, rows: number) => Array.from({ length: rows }, (_, r) => ({ row: r, col: 0, value: `${tag}${r}` }));
const SHEETS: FakeSheet[] = [
  { name: "Sales", cells: cells("s", 400) },
  { name: "Costs", cells: cells("c", 400), layout: { zoom: 150 } },
  { name: "Notes", cells: cells("n", 10) },
];

interface Fetch {
  sheet: string;
  rows: Span;
  signal: AbortSignal;
  resolve(): void;
}

/** A viewer over three sheets; `manual` fetches wait for `resolve`. */
function mount(manual = false) {
  const wb = fakeWorkbook(SHEETS);
  let shown = "Sales";
  const fetches: Fetch[] = [];
  const fetchTile = vi.fn((rows: Span, cols: Span, signal: AbortSignal) => {
    const sheet = shown;
    const bytes = wb.tile(sheet, rows[0], cols[0], rows[1] - rows[0], cols[1] - cols[0]);
    if (!manual) return Promise.resolve(bytes);
    return new Promise<ArrayBuffer | Uint8Array>((res) => fetches.push({ sheet, rows, signal, resolve: () => res(bytes) }));
  });
  const layout = (name: string, extra: Partial<SheetLayoutJson> = {}): SheetLayoutJson => ({
    ...wb.layout(name),
    sheetIndex: SHEETS.findIndex((s) => s.name === name),
    sheetNames: SHEETS.map((s) => s.name),
    ...extra,
  });
  const container = document.createElement("div");
  document.body.appendChild(container);
  const viewer = new GridViewer(container, { layout: layout("Sales"), fetchTile });
  const show = (name: string, extra: Partial<SheetLayoutJson> = {}) => {
    shown = name;
    viewer.reset(layout(name, extra));
  };
  const scroll = (top: number) => {
    viewer.element.scrollTop = top;
    viewer.element.dispatchEvent(new Event("scroll"));
  };
  const resolveAll = () => {
    for (const f of fetches.splice(0)) f.resolve();
  };
  return { viewer, fetchTile, fetches, show, scroll, resolveAll };
}

describe("GridViewer sheet switches (VIEWER-07E)", () => {
  it("switching back repaints from the kept tiles at once, with no fetch, and restores scroll, zoom and selection", async () => {
    const { viewer, fetchTile, show, scroll } = mount();
    await settle();
    scroll(TILE_ROWS * 20 * 2);
    await settle();
    viewer.select(130, 0);
    const salesFetches = fetchTile.mock.calls.length;
    expect(salesFetches).toBeGreaterThan(1);

    show("Costs");
    expect(viewer.element.scrollTop).toBe(0);
    expect(viewer.zoom()).toBe(1.5);
    expect(viewer.getSelection().range).toBe("");
    await settle();
    expect(texts(calls)).toContain("c0");
    viewer.setZoom(2);
    viewer.select(3, 0);
    const before = fetchTile.mock.calls.length;

    calls.length = 0;
    show("Sales");
    expect(viewer.element.scrollTop).toBe(TILE_ROWS * 20 * 2);
    expect(viewer.zoom()).toBe(1);
    expect(viewer.getSelection().range).toBe("A131");
    await settle();
    expect(fetchTile.mock.calls.length).toBe(before);
    expect(texts(calls)).toContain("s130");
    expect(texts(calls)).not.toContain("c130");

    show("Costs");
    expect(viewer.zoom()).toBe(2);
    expect(viewer.getSelection().range).toBe("A4");
    await settle();
    expect(fetchTile.mock.calls.length).toBe(before);
  });

  it("keeps the old frame until the first tile of a sheet never shown arrives", async () => {
    const { show, fetches, resolveAll } = mount(true);
    await settle();
    resolveAll();
    await settle();
    expect(texts(calls)).toContain("s0");

    calls.length = 0;
    show("Notes");
    await settle();
    // A fetch of the new sheet is out; nothing was painted over the old frame.
    expect(fetches.map((f) => f.sheet)).toEqual(["Notes"]);
    expect(calls.length).toBe(0);
    resolveAll();
    await settle();
    expect(texts(calls)).toContain("n0");
    expect(texts(calls)).not.toContain("s0");
  });

  it("paints the empty grid after the hold time when the first tile is slow", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "performance"] });
    const { show, resolveAll } = mount(true);
    await vi.advanceTimersByTimeAsync(0);
    for (const cb of frames.splice(0)) cb(0);
    resolveAll();
    await vi.advanceTimersByTimeAsync(0);
    for (const cb of frames.splice(0)) cb(0);
    calls.length = 0;
    show("Notes");
    for (const cb of frames.splice(0)) cb(0);
    expect(calls.length).toBe(0);
    await vi.advanceTimersByTimeAsync(GRID_SWITCH_HOLD_MS + 1);
    for (const cb of frames.splice(0)) cb(0);
    // Headers and gridlines of the new sheet, its cells still to come.
    expect(texts(calls)).toContain("A");
    expect(texts(calls)).not.toContain("s0");
  });

  it("aborts the old sheet's fetches; a tile that arrives after the switch is not shown", async () => {
    const { show, fetches } = mount(true);
    await settle();
    const old = fetches.splice(0);
    show("Notes");
    expect(old.every((f) => f.signal.aborted)).toBe(true);
    for (const f of old) f.resolve();
    await settle();
    expect(texts(calls)).not.toContain("s0");
  });

  it("fetches a kept sheet's tiles again when its layout became complete meanwhile, painting the old ones first", async () => {
    const { show, fetchTile, fetches, resolveAll } = mount(true);
    await settle();
    resolveAll();
    await settle();
    show("Costs", { complete: false, rowsRead: 401 });
    await settle();
    resolveAll();
    await settle();
    show("Sales");
    await settle();
    expect(fetches.length).toBe(0);
    const before = fetchTile.mock.calls.length;
    calls.length = 0;
    show("Costs", { complete: true, rowsRead: null });
    await settle();
    expect(fetchTile.mock.calls.length).toBeGreaterThan(before);
    expect(texts(calls)).toContain("c0");
  });

  it("a layout without sheetIndex drops every kept tile and starts at the top", async () => {
    const { viewer, show, scroll, fetchTile } = mount();
    await settle();
    scroll(1000);
    await settle();
    show("Costs");
    await settle();
    const before = fetchTile.mock.calls.length;
    show("Sales", { sheetIndex: undefined });
    expect(viewer.element.scrollTop).toBe(0);
    await settle();
    expect(fetchTile.mock.calls.length).toBeGreaterThan(before);
  });
});
