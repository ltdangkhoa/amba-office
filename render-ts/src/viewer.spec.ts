import { readdirSync, readFileSync } from "node:fs";
import { resolve, sep } from "node:path";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { PageLayout } from "./layout.js";
import { ERROR_TEXT, MAX_CANVAS_PIXELS, PageViewer, type PageViewerOptions } from "./viewer.js";

// ─── Harness: jsdom has no layout, canvas, rAF queue or media queries ───

let frames: FrameRequestCallback[] = [];
let W = 800;
let H = 1000;
let paints = 0;
let dprListeners: (() => void)[] = [];
let reduce = false;

const descriptors = ["clientWidth", "clientHeight"].map((p) => [p, Object.getOwnPropertyDescriptor(HTMLElement.prototype, p)] as const);

beforeEach(() => {
  frames = [];
  W = 800;
  H = 1000;
  paints = 0;
  dprListeners = [];
  reduce = false;
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => frames.push(cb));
  vi.stubGlobal("cancelAnimationFrame", () => {});
  vi.stubGlobal("devicePixelRatio", 2);
  vi.stubGlobal("matchMedia", (q: string) => ({
    matches: q.includes("reduced-motion") ? reduce : false,
    addEventListener: (_: string, f: () => void) => dprListeners.push(f),
    removeEventListener: (_: string, f: () => void) => (dprListeners = dprListeners.filter((g) => g !== f)),
  }));
  const isViewer = (el: HTMLElement) => el.classList.contains("amba-page-viewer");
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get() { return isViewer(this) ? W : 0; } });
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get() { return isViewer(this) ? H : 0; } });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(function (this: HTMLCanvasElement) {
    const state: Record<string | symbol, unknown> = { canvas: this };
    return new Proxy(state, {
      get: (t, p) => (p in t ? t[p] : p === "save" ? () => void paints++ : () => undefined),
      set: (t, p, v) => ((t[p] = v), true),
    }) as unknown as CanvasRenderingContext2D;
  } as never);
});

afterEach(() => {
  for (const [p, d] of descriptors) if (d) Object.defineProperty(HTMLElement.prototype, p, d);
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  document.body.replaceChildren();
});

/** Runs animation frames and settles promises until nothing is left to do. */
async function settle(): Promise<void> {
  for (let k = 0; k < 100; k++) {
    await new Promise((r) => setTimeout(r, 0));
    const f = frames.splice(0);
    if (f.length === 0) return;
    for (const cb of f) cb(0);
  }
}

/** A version 1 AMBD list of the given page size, optionally with one (fake) image. */
function ambd(w: number, h: number, image = false): ArrayBuffer {
  const b: number[] = [];
  const u32 = (v: number) => b.push(v & 0xff, (v >> 8) & 0xff, (v >> 16) & 0xff, (v >>> 24) & 0xff);
  const f32 = (v: number) => {
    const a = new Uint8Array(4);
    new DataView(a.buffer).setFloat32(0, v, true);
    b.push(...a);
  };
  b.push(65, 77, 66, 68, 1, 0, 0, 0);
  f32(w);
  f32(h);
  if (image) {
    u32(1);
    u32(9);
    b.push(...new TextEncoder().encode("image/png"));
  } else u32(0);
  u32(0); // fonts
  if (image) {
    u32(1);
    u32(0);
    u32(1);
    b.push(0);
  } else u32(0);
  u32(0); // items
  return new Uint8Array(b).buffer;
}

interface Call {
  index: number;
  signal: AbortSignal;
  resolve(v: ArrayBuffer | null): void;
  reject(e: unknown): void;
}

/** fetchPage whose calls resolve by hand. */
function manual() {
  const calls: Call[] = [];
  const fetchPage = (index: number, signal: AbortSignal) => new Promise<ArrayBuffer | null>((resolve, reject) => calls.push({ index, signal, resolve, reject }));
  return { calls, fetchPage };
}

/** fetchPage answering at once: the size of page i, or null past the end. */
function auto(size: (i: number) => [number, number] | null, image = false) {
  const calls: number[] = [];
  const fetchPage = vi.fn(async (i: number) => {
    calls.push(i);
    const s = size(i);
    return s ? ambd(s[0], s[1], image) : null;
  });
  return { calls, fetchPage };
}

function mount(opts: Partial<PageViewerOptions> & Pick<PageViewerOptions, "fetchPage">) {
  const container = document.createElement("div");
  document.body.appendChild(container);
  const viewer = new PageViewer(container, { pageCount: 100, defaultSize: { width: 600, height: 800 }, gap: 10, zoom: 1, overscan: 1, ...opts });
  const pages = () => [...container.querySelectorAll<HTMLDivElement>(".amba-page")];
  const indexes = () => pages().map((p) => Number(p.dataset.page)).sort((a, b) => a - b);
  const scroll = (y: number) => {
    viewer.element.scrollTop = y;
    viewer.element.dispatchEvent(new Event("scroll"));
  };
  return { container, viewer, pages, indexes, scroll };
}

describe("PageLayout", () => {
  it("stacks pages with gaps, finds pages by position and keeps anchors", () => {
    const l = new PageLayout(3, { width: 100, height: 200 }, [undefined, { width: 300, height: 50 }], 10, 2);
    expect([l.top(0), l.top(1), l.top(2), l.total()]).toEqual([10, 420, 530, 940]);
    expect(l.maxWidth()).toBe(300);
    expect([l.pageAt(0), l.pageAt(419), l.pageAt(420), l.pageAt(10_000)]).toEqual([0, 0, 1, 2]);
    expect(l.range(400, 600)).toEqual([0, 2]);
    const a = l.anchor(600);
    expect(a).toEqual({ index: 2, offset: 35 });
    l.setSize(0, { width: 100, height: 100 });
    expect(l.scrollFor(a)).toBe(600 - 200);
    expect(l.setSize(0, { width: 100, height: 100 })).toBe(false);
  });
});

describe("PageViewer", () => {
  it("sizes a spacer for every page and gives elements and canvases only to the window", async () => {
    const { fetchPage } = auto(() => [600, 800]);
    const { container, viewer, pages, indexes } = mount({ fetchPage, label: (i) => `Sheet1, page ${i + 1}` });
    await settle();
    const spacer = viewer.element.firstElementChild as HTMLElement;
    expect(spacer.style.height).toBe(`${10 + 100 * 810}px`);
    expect(indexes()).toEqual([0, 1, 2]);
    const p = pages().find((e) => e.dataset.page === "1")!;
    expect(p.getAttribute("role")).toBe("img");
    expect(p.getAttribute("aria-label")).toBe("Sheet1, page 2");
    expect(p.style.top).toBe("820px");
    const canvas = p.querySelector("canvas")!;
    expect([canvas.width, canvas.height, canvas.style.width]).toEqual([1200, 1600, "600px"]);
    expect(container.tabIndex).toBe(0);
    expect(paints).toBe(3);
  });

  it("keeps at most 3 fetches in flight, nearest first, and aborts pages that leave the window", async () => {
    const m = manual();
    const { scroll } = mount({ fetchPage: m.fetchPage, overscan: 3 });
    await settle();
    expect(m.calls.map((c) => c.index)).toEqual([0, 1, 2]);
    m.calls[0].resolve(ambd(600, 800));
    await settle();
    expect(m.calls.map((c) => c.index)).toEqual([0, 1, 2, 3]);
    scroll(50_000);
    await settle();
    expect(m.calls.slice(1, 4).every((c) => c.signal.aborted)).toBe(true);
    expect(m.calls.slice(4).map((c) => c.index)).toEqual([61, 62, 60]);
    expect(m.calls.slice(1).filter((c) => !c.signal.aborted).length).toBe(3);
    // A late answer for an aborted page is ignored.
    m.calls[1].resolve(ambd(600, 800));
    await settle();
    expect(m.calls.length).toBe(7);
  });

  it("re-lays out a page whose real size differs and keeps the page under the viewport in place", async () => {
    const { fetchPage } = auto((i) => (i === 4 ? [600, 400] : [600, 800]));
    const { viewer, pages } = mount({ fetchPage, pageCount: 10 });
    viewer.scrollToPage(5);
    expect(viewer.element.scrollTop).toBe(4050);
    await settle();
    expect(viewer.element.scrollTop).toBe(3650);
    const p5 = pages().find((e) => e.dataset.page === "5")!;
    expect(parseFloat(p5.style.top) - viewer.element.scrollTop).toBe(10);
    expect(pages().find((e) => e.dataset.page === "4")!.style.height).toBe("400px");
  });

  it("grows an unknown count as pages arrive and truncates at null", async () => {
    H = 100_000;
    const a = auto((i) => (i < 5 ? [600, 800] : null));
    const { viewer, indexes } = mount({ fetchPage: a.fetchPage, pageCount: null });
    await settle();
    expect(viewer.pageCount()).toBe(5);
    expect(indexes()).toEqual([0, 1, 2, 3, 4]);
    expect((viewer.element.firstElementChild as HTMLElement).style.height).toBe(`${10 + 5 * 810}px`);
    const b = auto((i) => (i < 3 ? [600, 800] : null));
    const known = mount({ fetchPage: b.fetchPage, pageCount: 10 });
    await settle();
    expect(known.viewer.pageCount()).toBe(3);
    expect(known.indexes()).toEqual([0, 1, 2]);
  });

  it("fires countchange after the count grows, truncates or resets, with pageCount() already updated", async () => {
    H = 100_000;
    const m = manual();
    const { viewer } = mount({ fetchPage: m.fetchPage, pageCount: null });
    const seen: Array<{ count: number; exact: boolean; now: number }> = [];
    viewer.addEventListener("countchange", (e) => {
      const d = (e as CustomEvent<{ count: number; exact: boolean }>).detail;
      seen.push({ ...d, now: viewer.pageCount() });
    });
    await settle();
    m.calls[0].resolve(ambd(600, 800));
    await settle();
    expect(seen).toEqual([{ count: 2, exact: false, now: 2 }]);
    m.calls[1].resolve(null);
    // A host reading the count when the event fires sees the truncated count.
    await settle();
    expect(seen.at(-1)).toEqual({ count: 1, exact: true, now: 1 });
    viewer.reset({ pageCount: 4, defaultSize: { width: 600, height: 800 } });
    expect(seen.at(-1)).toEqual({ count: 4, exact: true, now: 4 });
    viewer.reset({ pageCount: null, defaultSize: { width: 600, height: 800 } });
    expect(seen.at(-1)).toEqual({ count: 1, exact: false, now: 1 });
    // A null for the first page leaves no pages.
    await settle();
    const last = m.calls.at(-1)!;
    expect(last.index).toBe(0);
    last.resolve(null);
    await settle();
    expect(seen.at(-1)).toEqual({ count: 0, exact: true, now: 0 });
    const n = seen.length;
    await settle();
    expect(seen.length).toBe(n);
  });

  it("countchange fires once per change while an unknown count grows, the last one exact", async () => {
    const a = auto((i) => (i < 2 ? [600, 800] : null));
    const { viewer } = mount({ fetchPage: a.fetchPage, pageCount: null });
    const seen: Array<{ count: number; exact: boolean }> = [];
    viewer.addEventListener("countchange", (e) => seen.push((e as CustomEvent<{ count: number; exact: boolean }>).detail));
    await settle();
    expect(viewer.pageCount()).toBe(2);
    expect(seen.at(-1)).toEqual({ count: 2, exact: true });
    expect(seen.every((d, i) => i === 0 || d.count !== seen[i - 1].count || d.exact !== seen[i - 1].exact)).toBe(true);
  });

  it("shows a text placeholder for a failing page, reports it once and does not refetch it", async () => {
    const onPageError = vi.fn();
    const fetchPage = vi.fn(async (i: number) => {
      if (i === 1) throw new Error("ipc failed");
      if (i === 2) return new Uint8Array([1, 2, 3]).buffer;
      return ambd(600, 800);
    });
    const { viewer, pages, scroll } = mount({ fetchPage, onPageError });
    const events: number[] = [];
    viewer.addEventListener("error", (e) => events.push((e as CustomEvent).detail.index));
    await settle();
    expect(onPageError.mock.calls.map((c) => c[0]).sort()).toEqual([1, 2]);
    expect(events.sort()).toEqual([1, 2]);
    const p1 = pages().find((e) => e.dataset.page === "1")!;
    expect(p1.querySelector(".amba-page-error")!.textContent).toBe(ERROR_TEXT);
    scroll(20_000);
    await settle();
    scroll(0);
    await settle();
    expect(fetchPage.mock.calls.filter((c) => c[0] === 1).length).toBe(1);
    expect(pages().find((e) => e.dataset.page === "1")!.querySelector(".amba-page-error")).not.toBeNull();
  });

  it("zooms with fit-width and numbers, repaints at the new scale and keeps the current page", async () => {
    const { fetchPage } = auto(() => [600, 800]);
    const { viewer, pages } = mount({ fetchPage, zoom: "fit-width", gap: 16 });
    expect(viewer.zoom()).toBeCloseTo(768 / 600);
    const changes: unknown[] = [];
    viewer.addEventListener("zoomchange", (e) => changes.push((e as CustomEvent).detail));
    viewer.scrollToPage(3);
    await settle();
    expect(viewer.currentPage()).toBe(3);
    viewer.setZoom(2);
    await settle();
    expect(changes).toEqual([{ zoom: 2, mode: 2 }]);
    expect(viewer.currentPage()).toBe(3);
    const c = pages().find((e) => e.dataset.page === "3")!.querySelector("canvas")!;
    expect([c.width, c.style.width]).toEqual([2400, "1200px"]);
    viewer.setZoom(100);
    await settle();
    expect(c.width * c.height).toBeLessThanOrEqual(MAX_CANVAS_PIXELS);
    expect(c.style.width).toBe(`${600 * 16}px`);
  });

  it("repaints when the device pixel ratio changes", async () => {
    const { fetchPage } = auto(() => [600, 800]);
    const { pages } = mount({ fetchPage });
    await settle();
    const before = paints;
    vi.stubGlobal("devicePixelRatio", 3);
    for (const f of dprListeners.splice(0)) f();
    await settle();
    expect(paints - before).toBe(3);
    expect(pages()[0].querySelector("canvas")!.width).toBe(1800);
    expect(dprListeners.length).toBe(1);
  });

  it("keeps an LRU of decoded lists and closes the images of evicted ones", async () => {
    const close = vi.fn();
    const { fetchPage, calls } = auto(() => [600, 800], true);
    const decodeImage = vi.fn(async () => ({ width: 1, height: 1, close }) as unknown as ImageBitmap);
    const { viewer, scroll } = mount({ fetchPage, decodeImage, pageCount: 40, overscan: 0 });
    for (let i = 0; i < 40; i++) {
      scroll(10 + i * 810);
      await settle();
    }
    const fetched = new Set(calls).size;
    expect(fetched).toBe(40);
    expect(close).toHaveBeenCalledTimes(fetched - 12);
    viewer.destroy();
    expect(close).toHaveBeenCalledTimes(fetched);
  });

  it("shows a page before pictures that take long, and paints it again with them", async () => {
    const { fetchPage } = auto(() => [600, 800], true);
    const arrive: Array<() => void> = [];
    const decodeImage = vi.fn(() => new Promise<ImageBitmap>((yes) => arrive.push(() => yes({ width: 1, height: 1, close() {} } as unknown as ImageBitmap))));
    mount({ fetchPage, decodeImage, pageCount: 1 });
    await settle();
    expect(paints).toBe(0);
    await vi.waitFor(() => expect(paints).toBe(1));
    for (const go of arrive) go();
    await vi.waitFor(() => expect(paints).toBe(2));
  });

  it("schedules at most one frame per burst of scroll events and nothing while idle", async () => {
    const { fetchPage } = auto(() => [600, 800]);
    const { scroll } = mount({ fetchPage });
    await settle();
    expect(frames.length).toBe(0);
    for (let i = 0; i < 5; i++) scroll(i * 100);
    expect(frames.length).toBe(1);
  });

  it("scrolls with PageUp, PageDown, Home and End on the focused container, smoothly unless motion is reduced", async () => {
    const { fetchPage } = auto(() => [600, 800]);
    const { container, viewer } = mount({ fetchPage, pageCount: 10 });
    const key = (k: string) => container.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }));
    reduce = true;
    expect(key("PageDown")).toBe(false);
    expect(viewer.element.scrollTop).toBe(900);
    key("End");
    expect(viewer.element.scrollTop).toBe(10 + 10 * 810 - H);
    key("PageUp");
    expect(viewer.element.scrollTop).toBe(10 + 10 * 810 - H - 900);
    key("Home");
    expect(viewer.element.scrollTop).toBe(0);
    expect(key("a")).toBe(true);
    reduce = false;
    const scrollTo = vi.fn();
    (viewer.element as unknown as { scrollTo: unknown }).scrollTo = scrollTo;
    key("PageDown");
    expect(scrollTo).toHaveBeenCalledWith({ top: 900, behavior: "smooth" });
  });

  it("fires pagechange as the page in the middle of the viewport changes", async () => {
    const { fetchPage } = auto(() => [600, 800]);
    const { viewer } = mount({ fetchPage });
    const seen: number[] = [];
    viewer.addEventListener("pagechange", (e) => seen.push((e as CustomEvent).detail.index));
    await settle();
    viewer.scrollToPage(7);
    await settle();
    expect(seen).toEqual([0, 7]);
    expect(viewer.currentPage()).toBe(7);
  });

  it("reset switches to another sequence: aborts fetches, drops pages and ignores late answers", async () => {
    const m = manual();
    const { viewer, indexes } = mount({ fetchPage: m.fetchPage });
    await settle();
    const first = m.calls.slice();
    viewer.reset({ pageCount: 2, defaultSize: { width: 300, height: 300 } });
    expect(first.every((c) => c.signal.aborted)).toBe(true);
    await settle();
    expect(viewer.pageCount()).toBe(2);
    first[0].resolve(ambd(999, 999));
    await settle();
    expect(indexes()).toEqual([0, 1]);
    expect((viewer.element.firstElementChild as HTMLElement).style.height).toBe(`${10 + 2 * 310}px`);
  });

  it("destroy aborts fetches, removes its elements and stops scheduling", async () => {
    const m = manual();
    const { container, viewer, scroll } = mount({ fetchPage: m.fetchPage });
    await settle();
    viewer.destroy();
    expect(m.calls.every((c) => c.signal.aborted)).toBe(true);
    expect(container.children.length).toBe(0);
    scroll(500);
    expect(frames.length).toBe(0);
    expect(dprListeners.length).toBe(0);
  });

  it("stays within a strict CSP: no innerHTML, eval, style tags or object URLs (grid/ included)", () => {
    // Every source, the grid's included.
    const files = readdirSync(import.meta.dirname, { recursive: true, encoding: "utf8" }).filter((f) => f.endsWith(".ts") && !f.endsWith(".spec.ts"));
    expect(files).toEqual(expect.arrayContaining(["viewer.ts", "dom.ts", "fonts.ts", "paint.ts", "text.ts", "selection.ts", "find.ts", "textLayer.ts"]));
    expect(files).toEqual(expect.arrayContaining(["grid/viewer.ts", "grid/tabs.ts", "grid/paintGrid.ts", "grid/gridSelection.ts", "grid/tiles.ts"].map((f) => f.split("/").join(sep))));
    for (const f of files) {
      // Code only: the doc comments name what is avoided.
      const src = readFileSync(resolve(import.meta.dirname, f), "utf8").replace(/\/\*[\s\S]*?\*\//g, "").replace(/^\s*\/\/.*$/gm, "");
      expect(src, f).not.toMatch(/innerHTML|outerHTML|insertAdjacentHTML|\beval\(|new Function|createElement\("style"\)|createObjectURL|["'`](data|blob):/);
    }
  });
});
