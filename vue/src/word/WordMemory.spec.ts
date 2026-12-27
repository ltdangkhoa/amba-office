// What the page view keeps in the page for a long file: pixels of canvases, decoded pages and pictures.
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import type { DisplayList } from "amba-office-render";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { defineComponent, h } from "vue";
import { bareDocumentPort, noHistory } from "../document/port.testkit";

const decoded = vi.hoisted(() => ({ lists: [] as DisplayList[], at: [] as number[] }));
vi.mock("amba-office-render", async (orig) => ({ ...(await orig<typeof import("amba-office-render")>()), decodeDisplayList: (b: Uint8Array) => decoded.lists[b[0] + 256 * b[1]] }));

import { IDLE_PICTURE_PIXELS } from "../document/pictures";
import { provideWordPort, WordEditor, type WordHost, type WordPort } from "./index";
import { CANVAS_PIXELS } from "./pageParts";
import { pictures } from "./pictures";
import { PAGE_CACHE } from "./useWordPages";
import WordPageCanvas from "./WordPageCanvas.vue";
import { fakeContext, fakeDocument } from "./word.testkit";

const PAGES = 300;
const VIEW = { w: 1200, h: 800 };
let w: VueWrapper | null = null;
let asked: number[] = [];
/** Every page canvas that was ever drawn on, and what was drawn. */
let drawn = new Set<HTMLCanvasElement>();
let bitmaps = { open: 0, pixels: 0 };
let paints = 0;
const settle = async () => {
  for (let i = 0; i < 4; i++) {
    await flushPromises();
    await new Promise((r) => setTimeout(r, 0));
  }
};
const px = (c: HTMLCanvasElement) => c.width * c.height;
const sum = (all: Iterable<HTMLCanvasElement>) => [...all].reduce((n, c) => n + px(c), 0);

/** 300 pages, each with a picture of 12 megapixels when `pictured`. */
async function open(zoom: number | "fit", pictured = false, viewer: WordPort["viewer"] = true) {
  const doc = fakeDocument(Array.from({ length: PAGES }, (_, i) => ({ text: `Page ${i + 1}`, pageBreak: i > 0 })));
  decoded.lists = doc.lists.map((l) => (pictured ? { ...l, images: [{ mime: "image/png", data: new Uint8Array(4) }] as never, items: [...l.items, { kind: "image", image: 0, dest: { x: 72, y: 300, w: 100, h: 100 }, crop: null } as never] } : l));
  const host = {
    layout: async () => doc.layout,
    firstPages: async () => doc.layout,
    layoutUpdate: () => Promise.reject(new Error("no updates")),
    // Without lines: only what is drawn counts here.
    page: async (page: number, _name: string, _markup: boolean, lines: boolean) => {
      if (lines) throw new Error("no lines");
      asked.push(page);
      return new Uint8Array([page % 256, page >> 8]);
    },
  } as unknown as WordHost;
  const port = { ...bareDocumentPort("a.docx"), host: () => host, viewer, extras: () => ({ marksFor: () => [], menuItems: () => [], history: noHistory }) } as unknown as WordPort;
  w = mount(defineComponent({ setup: () => (provideWordPort(port), () => h(WordEditor)) }), { attachTo: document.body });
  await settle();
  const vm = w.findComponent(WordEditor).vm as unknown as { setZoom(z: number | "fit"): void; scrollToY(y: number): void; goPage(p: number): void; lists: Map<number, DisplayList> };
  vm.setZoom(zoom);
  await settle();
  const live = () => [...document.querySelectorAll<HTMLCanvasElement>(".wpv-page canvas")].filter((c) => px(c) > 0);
  /** Whether every pixel of the window that lies on a page has a drawn canvas under it. */
  const covered = (top: number) => {
    for (const page of document.querySelectorAll<HTMLElement>(".wpv-page")) {
      const start = parseFloat(page.style.top);
      const height = parseFloat(page.querySelector<HTMLElement>(".word-page")!.style.height);
      const [a, b] = [Math.max(top, start), Math.min(top + VIEW.h, start + height)];
      if (b <= a) continue;
      const canvas = page.querySelector("canvas")!;
      const from = start + (parseFloat(canvas.style.top) || 0);
      if (!px(canvas) || from > a + 0.01 || from + parseFloat(canvas.style.height) < b - 0.01) return false;
    }
    return true;
  };
  return { vm, live, covered };
}

beforeEach(() => {
  asked = [];
  drawn = new Set();
  bitmaps = { open: 0, pixels: 0 };
  paints = 0;
  vi.spyOn(console, "warn").mockImplementation(() => {});
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(VIEW.w);
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(VIEW.h);
  vi.stubGlobal("devicePixelRatio", 2);
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(function (this: HTMLCanvasElement) {
    if (this.classList.contains("word-page-canvas")) {
      drawn.add(this);
      paints++;
    }
    return Object.assign(fakeContext().ctx, { canvas: this }) as never;
  });
  vi.stubGlobal("requestAnimationFrame", (fn: FrameRequestCallback) => (fn(0), 1));
  vi.stubGlobal("createImageBitmap", async () => {
    bitmaps.open++;
    bitmaps.pixels += 12e6;
    let shut = false;
    return { width: 4000, height: 3000, close: () => !shut && ((shut = true), bitmaps.open--, (bitmaps.pixels -= 12e6)) };
  });
});
afterEach(() => {
  w?.unmount();
  w = null;
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("a Word file of 300 pages on a screen of ratio 2", () => {
  // Three windows of the page's width at most: before, whole pages.
  it.each([
    [50, 5e6],
    [100, 8e6],
    [200, 16e6],
    ["fit" as const, 12e6],
  ])("at %s %% it has pixels for what is seen and a margin, at rest and while scrolling", async (zoom, most) => {
    const e = await open(zoom);
    let [peak, count] = [0, 0];
    for (let top = 0; top < 12_000; top += 130) {
      e.vm.scrollToY(top);
      await flushPromises();
      expect(e.covered(top)).toBe(true);
      peak = Math.max(peak, sum(e.live()));
      count = Math.max(count, e.live().length);
      // One that left the page keeps nothing.
      expect(sum([...drawn].filter((c) => !c.isConnected))).toBe(0);
    }
    if (process.env.MEM_REPORT) console.log(`word ${zoom}: ${count} canvases, ${(peak / 1e6).toFixed(1)} MP, ${paints} paints`);
    expect(peak).toBeLessThan(most);
    expect(peak).toBeLessThan(CANVAS_PIXELS);
  });

  it("draws a page that comes back from what it has, in the same frame, without a new request", async () => {
    const e = await open(200);
    e.vm.goPage(3);
    await settle();
    e.vm.goPage(6);
    await settle();
    const before = asked.length;
    e.vm.goPage(3);
    await flushPromises();
    expect(asked.length).toBe(before);
    expect(e.covered(document.querySelector<HTMLElement>(".wpv-body")!.scrollTop)).toBe(true);
  });

  it("keeps few decoded pages and pictures, and nothing once it is closed", async () => {
    const e = await open(100, true);
    for (let p = 0; p < 60; p++) {
      e.vm.goPage(p);
      await settle();
    }
    const shown = document.querySelectorAll(".wpv-page").length;
    if (process.env.MEM_REPORT) console.log(`word pictures: ${bitmaps.open} open, ${bitmaps.pixels / 1e6} MP, ${shown} pages mounted`);
    expect(e.vm.lists.size).toBeLessThanOrEqual(PAGE_CACHE + shown);
    expect(bitmaps.pixels).toBeLessThanOrEqual(IDLE_PICTURE_PIXELS + shown * 12e6);
    expect(pictures.held().shown).toBe(shown);
    w!.unmount();
    w = null;
    expect(bitmaps.open).toBe(0);
    expect(pictures.held()).toEqual({ shown: 0, idle: 0, idlePixels: 0 });
    expect(sum(drawn)).toBe(0);
  });
});

describe("a strip of a page", () => {
  const list = (): DisplayList => fakeDocument([{ text: "a" }]).lists[0];
  const page = (over: object) => mount(WordPageCanvas, { props: { page: 0, list: list(), widthPt: 612, heightPt: 792, scale: 2, dpr: 2, marks: [], ...over } });

  it("is drawn where it lies on the page, on whole device pixels", async () => {
    const moves: number[][] = [];
    vi.mocked(HTMLCanvasElement.prototype.getContext).mockImplementation(function (this: HTMLCanvasElement) {
      return Object.assign(fakeContext().ctx, { canvas: this, setTransform: (...m: number[]) => moves.push(m) }) as never;
    });
    w = page({ part: { top: 801, height: 400 } });
    await settle();
    const canvas = w.find("canvas").element;
    expect([canvas.width, canvas.height, canvas.style.top, canvas.style.height]).toEqual([2448, 400, "400.5px", "200px"]);
    expect(moves).toContainEqual([4, 0, 0, 4, 0, -801]);
    await w.setProps({ part: { top: 0, height: 0 } });
    await settle();
    expect(px(canvas)).toBe(0);
    await w.setProps({ part: { top: 0, height: 3168 } });
    await settle();
    // The same canvas again, whole.
    expect(w.find("canvas").element).toBe(canvas);
    expect([canvas.width, canvas.height, canvas.style.top, canvas.style.height]).toEqual([2448, 3168, "", "1584px"]);
  });

  it("gives way to the whole page while typed text moves what is below it", async () => {
    w = page({ part: { top: 800, height: 400 }, patch: { texts: [], covers: [], bars: [], clip: null, reflow: [{ kind: "move", y: 100, dy: 14, bottom: 700, end: 600 }] } });
    await settle();
    expect(w.find("canvas").element.height).toBe(3168);
  });
});
