// What the slide view keeps in the page for a long deck: pixels of canvases, decoded slides and pictures.
import type { DisplayList } from "amba-office-render";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { IDLE_PICTURE_PIXELS } from "../document/pictures";
import { fakeContext } from "../word/word.testkit";

const make = vi.hoisted(() => ({ list: null as (() => DisplayList) | null }));
vi.mock("amba-office-render", async (orig) => ({ ...(await orig<typeof import("amba-office-render")>()), decodeDisplayList: () => make.list!() }));

import { openDeck } from "./editor.testkit";
import { SlideEditor } from "./index";
import { pictures } from "./pictures";
import { fakeDeck } from "./slides.testkit";
import { SLIDE_BYTES } from "./useSlideDeck";

const MB = 1024 * 1024;
let deck: Awaited<ReturnType<typeof openDeck>> | null = null;
let open = 0;
const drawn = new Set<HTMLCanvasElement>();
const sum = () => [...drawn].reduce((n, c) => n + c.width * c.height, 0);

beforeEach(() => {
  open = 0;
  drawn.clear();
  vi.stubGlobal("devicePixelRatio", 2);
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(1200);
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(800);
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(function (this: HTMLCanvasElement) {
    drawn.add(this);
    return Object.assign(fakeContext().ctx, { canvas: this }) as never;
  });
  vi.stubGlobal("createImageBitmap", async () => {
    open++;
    let shut = false;
    return { width: 2000, height: 1000, close: () => !shut && ((shut = true), open--) };
  });
  // A photo of 4 MB on every slide; only its length is looked at.
  const base = fakeDeck([{ title: "One" }]).lists[0];
  const photo = { mime: "image/jpeg", data: Object.defineProperty(new Uint8Array(1), "byteLength", { value: 4 * MB }) };
  make.list = () => ({ ...base, images: [photo] });
});
afterEach(() => {
  deck?.w.unmount();
  deck = null;
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it("a deck of 100 photos keeps those near the slide shown, asks again for one that went, and keeps nothing once closed", async () => {
  deck = await openDeck({ slides: Array.from({ length: 100 }, (_, i) => ({ title: `S${i}` })), port: { viewer: { navigator: true } } });
  const { w, settle } = deck;
  const vm = w.findComponent(SlideEditor).vm as unknown as { go(i: number): void; lists: Map<number, DisplayList> };
  let peak = 0;
  for (let i = 0; i < 100; i += 3) {
    vm.go(i);
    await settle();
    peak = Math.max(peak, sum());
    expect(vm.lists.has(i)).toBe(true);
  }
  const shown = pictures.held().shown;
  if (process.env.MEM_REPORT) console.log(`slides: ${(peak / 1e6).toFixed(1)} MP, ${shown} canvases, ${vm.lists.size} slides kept, ${open} pictures`);
  expect(peak).toBeLessThan(8e6);
  expect(vm.lists.size * 4 * MB).toBeLessThanOrEqual(Math.max(SLIDE_BYTES, (shown + 3) * 4 * MB));
  expect(open * 2e6).toBeLessThanOrEqual(IDLE_PICTURE_PIXELS + shown * 2e6);
  expect(vm.lists.has(0)).toBe(false);
  vm.go(0);
  await settle();
  expect(vm.lists.has(0)).toBe(true);
  w.unmount();
  deck = null;
  expect([open, sum(), pictures.held()]).toEqual([0, 0, { shown: 0, idle: 0, idlePixels: 0 }]);
});
