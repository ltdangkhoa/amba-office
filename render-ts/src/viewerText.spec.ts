import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { PageViewer, type PageViewerOptions } from "./viewer.js";

// ─── Harness: jsdom has no layout, canvas, rAF queue or media queries ───
// Pages are 600 × 800 points at zoom 1 with a 10 px gap in an 800 × 1000 viewport whose
// client rect starts at (0, 0): page i's point (x, y) is client (100 + x, 10 + 810 i + y − scrollTop).

let frames: FrameRequestCallback[] = [];
let reduce = false;
let canvasCalls = 0;
const descriptors = ["clientWidth", "clientHeight"].map((p) => [p, Object.getOwnPropertyDescriptor(HTMLElement.prototype, p)] as const);

beforeEach(() => {
  frames = [];
  reduce = false;
  canvasCalls = 0;
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => frames.push(cb));
  vi.stubGlobal("cancelAnimationFrame", () => {});
  vi.stubGlobal("devicePixelRatio", 1);
  vi.stubGlobal("matchMedia", (q: string) => ({ matches: q.includes("reduced-motion") ? reduce : false, addEventListener() {}, removeEventListener() {} }));
  const isViewer = (el: HTMLElement) => el.classList.contains("amba-page-viewer");
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get() { return isViewer(this) ? 800 : 0; } });
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get() { return isViewer(this) ? 1000 : 0; } });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(function (this: HTMLCanvasElement) {
    const state: Record<string | symbol, unknown> = { canvas: this };
    return new Proxy(state, {
      get: (t, p) => (p in t ? t[p] : () => void canvasCalls++),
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

async function settle(): Promise<void> {
  for (let k = 0; k < 100; k++) {
    await new Promise((r) => setTimeout(r, 0));
    const f = frames.splice(0);
    if (f.length === 0) return;
    for (const cb of f) cb(0);
  }
}

/** A version 1 AMBD page of 600 × 800 with one font and runs of size 20, one glyph per character every 10 points. */
function ambd(runs: [text: string, x: number, y: number][]): ArrayBuffer {
  const b: number[] = [];
  const u8 = (v: number) => b.push(v & 0xff);
  const u16 = (v: number) => b.push(v & 0xff, (v >> 8) & 0xff);
  const u32 = (v: number) => b.push(v & 0xff, (v >> 8) & 0xff, (v >> 16) & 0xff, (v >>> 24) & 0xff);
  const f32 = (v: number) => {
    const a = new Uint8Array(4);
    new DataView(a.buffer).setFloat32(0, v, true);
    b.push(...a);
  };
  const strings = ["Test", ...runs.map((r) => r[0])];
  b.push(65, 77, 66, 68);
  u16(1);
  u16(0);
  f32(600);
  f32(800);
  u32(strings.length);
  for (const s of strings) {
    const bytes = new TextEncoder().encode(s);
    u32(bytes.length);
    b.push(...bytes);
  }
  u32(1); // font: family, weight, flags, pad, face, wght
  u32(0);
  u16(400);
  u8(0);
  u8(0);
  u32(0);
  f32(0);
  u32(0); // images
  u32(runs.length);
  runs.forEach(([text, x, y], i) => {
    u8(5);
    u32(0);
    f32(20);
    u32(0x000000ff);
    f32(x);
    f32(y);
    f32(0);
    u32(i + 1);
    const chars = Array.from(text);
    u32(chars.length);
    chars.forEach((_, k) => {
      u16(1);
      f32(k * 10);
      f32(0);
    });
  });
  return new Uint8Array(b).buffer;
}

const PAGES: [string, number, number][][] = [
  [["Hello world", 10, 100], ["second line", 10, 130]],
  [["page two text", 10, 100]],
  [["three", 10, 100]],
];

function mount(opts: Partial<PageViewerOptions> = {}) {
  const container = document.createElement("div");
  document.body.appendChild(container);
  const fetchPage = vi.fn(async (i: number) => ambd(PAGES[i] ?? [["filler", 10, 100]]));
  const viewer = new PageViewer(container, { pageCount: 3, defaultSize: { width: 600, height: 800 }, gap: 10, zoom: 1, overscan: 1, fetchPage, ...opts });
  const at = (page: number, x: number, y: number) => ({ clientX: 100 + x, clientY: 10 + 810 * page + y - viewer.element.scrollTop });
  const mouse = (type: string, page: number, x: number, y: number, init: MouseEventInit = {}) => {
    const target = type === "mousedown" ? viewer.element : document;
    target.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, button: 0, detail: 1, ...at(page, x, y), ...init }));
  };
  const marks = (page: number, cls: string) => [...container.querySelectorAll<HTMLDivElement>(`.amba-page[data-page="${page}"] .amba-page-overlay .${cls}`)];
  return { container, viewer, fetchPage, mouse, marks };
}

describe("PageViewer selection", () => {
  it("drags across runs and pages in reading order, paints an overlay and never the canvas", async () => {
    const { viewer, mouse, marks } = mount();
    const changes: boolean[] = [];
    viewer.addEventListener("selectionchange", (e) => changes.push((e as CustomEvent).detail.empty));
    await settle();
    const painted = canvasCalls;
    // From the left half of "w" (x 70..80) on page 0 to the right half of "o" (x 80..90) on page 1.
    mouse("mousedown", 0, 72, 95);
    mouse("mousemove", 1, 88, 95);
    mouse("mouseup", 1, 88, 95);
    await settle();
    expect(viewer.getSelectionText()).toBe("world\nsecond line\npage two");
    expect(changes[changes.length - 1]).toBe(false);
    const hl = marks(0, "amba-selection");
    expect(hl.length).toBe(2);
    expect(hl[0].style.left).toBe(`${(70 / 600) * 100}%`);
    expect(hl[0].style.background).not.toBe("");
    expect(marks(1, "amba-selection").length).toBe(1);
    expect(canvasCalls).toBe(painted);
    // Moving after mouseup changes nothing.
    mouse("mousemove", 2, 10, 95);
    expect(viewer.getSelectionText()).toBe("world\nsecond line\npage two");
    viewer.clearSelection();
    await settle();
    expect(viewer.getSelectionText()).toBe("");
    expect(changes[changes.length - 1]).toBe(true);
    expect(marks(0, "amba-selection").length).toBe(0);
  });

  it("selects a word on double click, a line on triple click and everything with selectAll", async () => {
    const { viewer, mouse } = mount();
    await settle();
    mouse("mousedown", 0, 22, 95, { detail: 2 });
    expect(viewer.getSelectionText()).toBe("Hello");
    mouse("mousedown", 0, 75, 125, { detail: 3 });
    expect(viewer.getSelectionText()).toBe("second line");
    viewer.selectAll();
    expect(viewer.getSelectionText()).toBe("Hello world\nsecond line\npage two text\nthree");
  });

  it("copies with Cmd/Ctrl+C through the clipboard API, else through the copy event", async () => {
    const { container, viewer, mouse } = mount();
    await settle();
    mouse("mousedown", 0, 22, 95, { detail: 2 });
    expect(document.activeElement).toBe(container);
    const writeText = vi.fn(async () => {});
    vi.stubGlobal("navigator", { clipboard: { writeText } });
    const key = (init: KeyboardEventInit) => container.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }));
    expect(key({ key: "c", metaKey: true })).toBe(false);
    expect(writeText).toHaveBeenCalledWith("Hello");
    vi.stubGlobal("navigator", {});
    expect(key({ key: "c", ctrlKey: true })).toBe(true);
    const data = new Map<string, string>();
    const copy = new Event("copy", { bubbles: true, cancelable: true }) as ClipboardEvent;
    Object.defineProperty(copy, "clipboardData", { value: { setData: (t: string, v: string) => data.set(t, v) } });
    container.dispatchEvent(copy);
    expect(data.get("text/plain")).toBe("Hello");
    expect(copy.defaultPrevented).toBe(true);
    expect(key({ key: "a", metaKey: true })).toBe(false);
    expect(viewer.getSelectionText()).toContain("three");
  });

  it("shows the text cursor over runs only", async () => {
    const { viewer } = mount();
    await settle();
    viewer.element.dispatchEvent(new MouseEvent("mousemove", { bubbles: true, clientX: 100 + 15, clientY: 10 + 95 }));
    expect(viewer.element.style.cursor).toBe("text");
    viewer.element.dispatchEvent(new MouseEvent("mousemove", { bubbles: true, clientX: 100 + 15, clientY: 10 + 500 }));
    expect(viewer.element.style.cursor).toBe("");
  });

  it("does nothing with the mouse when not selectable", async () => {
    const { viewer, mouse } = mount({ selectable: false });
    await settle();
    mouse("mousedown", 0, 22, 95, { detail: 2 });
    viewer.selectAll();
    expect(viewer.getSelectionText()).toBe("");
    viewer.element.dispatchEvent(new MouseEvent("mousemove", { bubbles: true, clientX: 115, clientY: 105 }));
    expect(viewer.element.style.cursor).toBe("");
  });
});

describe("PageViewer find", () => {
  it("highlights matches page by page, marks the current one and steps through them", async () => {
    reduce = true;
    const { viewer, marks } = mount({ pageCount: 30 });
    const progress: unknown[] = [];
    viewer.addEventListener("findprogress", (e) => progress.push((e as CustomEvent).detail));
    await settle();
    const r = await viewer.find("T", { caseSensitive: false });
    await settle();
    // "Hello world"/"second line": 0; "page two text": 3; "three": 1; 27 × "filler": 0.
    expect(r).toEqual({ total: 4, current: 0 });
    expect(progress.length).toBe(30);
    expect(progress[29]).toEqual({ searched: 30, total: 30, matches: 4 });
    expect(marks(1, "amba-find-current").length).toBe(1);
    expect(marks(1, "amba-find-match").length).toBe(2);
    expect(viewer.findNext()).toEqual({ total: 4, current: 1 });
    expect(viewer.findPrev()).toEqual({ total: 4, current: 0 });
    expect(viewer.findPrev()).toEqual({ total: 4, current: 3 });
    // The match on page 2 is scrolled to instantly under reduced motion.
    expect(viewer.element.scrollTop).toBe(10 + 2 * 810 + 84 - 1000 / 3);
    viewer.clearFind();
    await settle();
    expect(marks(1, "amba-find-match").length + marks(2, "amba-find-current").length).toBe(0);
  });

  it("uses fetchText for pages not decoded, two at a time, and aborts on a new query", async () => {
    const signals: AbortSignal[] = [];
    const open = new Set<{ signal: AbortSignal }>();
    let most = 0;
    const fetchText = vi.fn((i: number, signal: AbortSignal) => {
      signals.push(signal);
      const load = { signal };
      open.add(load);
      // Loads of the live search (this fake ignores aborts, as a host may).
      most = Math.max(most, [...open].filter((l) => !l.signal.aborted).length);
      return new Promise<string | null>((resolve) => setTimeout(() => (open.delete(load), resolve(i % 2 ? "odd page" : "even")), 1));
    });
    const { viewer, fetchPage } = mount({ pageCount: 20, fetchText });
    await settle();
    const fetched = fetchPage.mock.calls.length;
    const first = viewer.find("odd");
    await new Promise((r) => setTimeout(r, 0));
    const second = viewer.find("even");
    expect(signals.length).toBeGreaterThan(0);
    expect(signals.every((s) => s.aborted)).toBe(true);
    expect(await first).toEqual({ total: 0, current: -1 });
    const r = await second;
    // Pages 0..2 are decoded (no "even" in them); 3..19 come from fetchText: 4, 6, ..., 18.
    expect(r.total).toBe(8);
    expect(most).toBe(2);
    expect(fetchPage.mock.calls.length).toBe(fetched);
  });

  it("decodes pages for their text when there is no fetchText, and smooth-scrolls without reduced motion", async () => {
    const { viewer, fetchPage } = mount({ pageCount: 50 });
    await settle();
    const scrollTo = vi.fn();
    (viewer.element as unknown as { scrollTo: unknown }).scrollTo = scrollTo;
    viewer.scrollToPage(40);
    await settle();
    const r = await viewer.find("filler");
    expect(r.total).toBe(47);
    expect(r.current).toBe(40 - 3);
    expect(new Set(fetchPage.mock.calls.map((c) => c[0])).size).toBe(50);
    viewer.findPrev();
    expect(scrollTo).toHaveBeenCalledWith(expect.objectContaining({ behavior: "smooth" }));
  });

  it("drops selection and find on reset", async () => {
    const { viewer } = mount();
    await settle();
    viewer.selectAll();
    await viewer.find("three");
    viewer.reset({ pageCount: 3, defaultSize: { width: 600, height: 800 } });
    expect(viewer.getSelectionText()).toBe("");
    expect(viewer.findNext()).toEqual({ total: 0, current: -1 });
  });
});
