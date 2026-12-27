// @vitest-environment jsdom
// A deck shown by its first slides while the rest is read.
import type { DisplayList } from "amba-office-render";
import { afterEach, describe, expect, it, vi } from "vitest";
import { effectScope, nextTick, ref } from "vue";

const drawn = vi.hoisted(() => ({ lists: [] as unknown[] }));
vi.mock("amba-office-render", async (orig) => ({ ...(await orig<typeof import("amba-office-render")>()), decodeDisplayList: (bytes: Uint8Array) => drawn.lists[bytes[0]] }));

import { fakeDeck, fakeReport } from "./slides.testkit";
import type { PptxSlideLayout } from "./types";
import { useSlideDeck } from "./useSlideDeck";

const settle = async () => {
  for (let i = 0; i < 20; i++) await Promise.resolve();
  await nextTick();
};

const scope = effectScope();
afterEach(() => vi.restoreAllMocks());

function open(slides: number, o: { at?: number; old?: boolean } = {}) {
  const whole = fakeDeck(fakeReport(slides));
  whole.layout.slides.forEach((s, i) => (s.digest = `d${i}`));
  drawn.lists = whole.lists;
  let answer!: (l: PptxSlideLayout) => void;
  let refuse!: (e: unknown) => void;
  const host = {
    firstSlides: vi.fn(async (count: number) => (count < slides ? { ...whole.layout, slideCount: count, slides: whole.layout.slides.slice(0, count), partial: slides } : whole.layout)),
    layout: vi.fn(() => new Promise<PptxSlideLayout>((yes, no) => ([answer, refuse] = [yes, no]))),
    slide: vi.fn(async (slide: number) => new Uint8Array([slide])),
  };
  if (o.old) delete (host as Partial<typeof host>).firstSlides;
  const version = ref("1:100");
  const port = { file: { key: () => "f", version: () => version.value }, host: () => host, errorText: (e: unknown) => String(e), isStale: () => false, locale: () => "en", closing: { leaving: () => null, held: () => null } };
  const deck = scope.run(() => useSlideDeck({ port: port as never, first: () => [o.at ?? 0] }))!;
  return { deck, host, whole, version, answer: (l = whole.layout) => answer(l), refuse: (e: unknown) => refuse(e) };
}

describe("a long deck", () => {
  it("shows its first slides, then all of them with those it has", async () => {
    const { deck, host, whole, answer } = open(40);
    await settle();
    expect(host.firstSlides).toHaveBeenCalledWith(12, "en");
    expect([deck.layout.value?.slideCount, deck.layout.value?.partial, deck.loading.value]).toEqual([12, 40, false]);
    deck.ensure([0, 1, 30]);
    await settle();
    expect(host.slide.mock.calls.map(([s]) => s)).toEqual([0, 1]);
    answer();
    await settle();
    expect(deck.layout.value).toBe(whole.layout);
    expect([...deck.lists.value]).toEqual([[0, whole.lists[0]], [1, whole.lists[1]]] satisfies [number, DisplayList][]);
    deck.ensure([1, 30]);
    await settle();
    expect(host.slide.mock.calls.map(([s]) => s)).toEqual([0, 1, 30]);
  });

  it("a slide on its way when the rest comes is asked for again", async () => {
    const { deck, host, answer } = open(40);
    await settle();
    host.slide.mockImplementationOnce(() => new Promise(() => {}));
    deck.ensure([3]);
    answer();
    await settle();
    deck.ensure([3]);
    await settle();
    expect(deck.lists.value.has(3)).toBe(true);
  });

  it("opens at a later slide", async () => {
    const { deck, host } = open(40, { at: 24 });
    await settle();
    expect(host.firstSlides).toHaveBeenCalledWith(25, "en");
    expect(deck.layout.value?.slideCount).toBe(25);
  });

  it("whose rest cannot be read is not shown by a part", async () => {
    const { deck, refuse } = open(40);
    await settle();
    refuse("took too long");
    await settle();
    expect([deck.layout.value, deck.error.value, deck.lists.value.size]).toEqual([null, "took too long", 0]);
  });

  it("that changes meanwhile is read as it is then", async () => {
    const { deck, host, whole, version, answer } = open(40);
    await settle();
    version.value = "2:100";
    await settle();
    expect(host.firstSlides).toHaveBeenCalledTimes(1);
    expect(host.layout).toHaveBeenCalledTimes(2);
    answer({ ...whole.layout, fileVersion: "2:100" });
    await settle();
    expect([deck.layout.value?.fileVersion, deck.layout.value?.partial]).toEqual(["2:100", undefined]);
  });
});

it("a short deck is read once", async () => {
  const { deck, host, whole } = open(5);
  await settle();
  expect(deck.layout.value).toBe(whole.layout);
  expect(deck.loading.value).toBe(false);
  expect(host.layout).not.toHaveBeenCalled();
});

it("a host without the first slides answers with the whole deck", async () => {
  const { deck, whole, answer } = open(40, { old: true });
  await settle();
  expect([deck.layout.value, deck.loading.value]).toEqual([null, true]);
  answer();
  await settle();
  expect(deck.layout.value).toBe(whole.layout);
});

it.each([5, 40])("another language or another file shows no slide of the one before, with a deck of %i", async (n) => {
  const [locale, key] = [ref("en"), ref("f")];
  const made = new Map(
    ["f en", "f vi", "g vi"].map((name) => {
      const deck = fakeDeck(fakeReport(n));
      deck.layout.slides.forEach((s, i) => (s.digest = `${name} ${i}`));
      return [name, deck];
    }),
  );
  const now = () => made.get(`${key.value} ${locale.value}`)!;
  const host = {
    firstSlides: async (count: number) => (count < n ? { ...now().layout, slideCount: count, slides: now().layout.slides.slice(0, count), partial: n } : now().layout),
    layout: async () => now().layout,
    slide: async (slide: number) => ((drawn.lists = now().lists), new Uint8Array([slide])),
  };
  const port = { file: { key: () => key.value, version: () => "1" }, host: () => host, errorText: String, isStale: () => false, locale: () => locale.value, closing: { leaving: () => null, held: () => null } };
  const deck = scope.run(() => useSlideDeck({ port: port as never, first: () => [0] }))!;
  const shown = async () => {
    await settle();
    deck.ensure([0, 1], true);
    await settle();
    return [0, 1].map((i) => now().lists.indexOf(deck.lists.value.get(i)!));
  };
  const got = [await shown()];
  locale.value = "vi";
  got.push(await shown());
  key.value = "g";
  got.push(await shown());
  expect(got).toEqual([[0, 1], [0, 1], [0, 1]]);
});

it("leaves no decoded picture behind when the view goes while those of a new version are decoded", async () => {
  const { host, whole, version, answer } = open(5);
  await settle();
  let [bitmaps, go] = [0, () => {}];
  vi.stubGlobal("createImageBitmap", () => new Promise((yes) => (go = () => (bitmaps++, yes({ width: 10, height: 10, close: () => void bitmaps-- })))));
  whole.lists[0].images = [{ mime: "image/png", data: new Uint8Array(4) }] as never;
  version.value = "2:100";
  await settle();
  answer({ ...whole.layout, fileVersion: "2:100", slides: whole.layout.slides.map((s) => ({ ...s, digest: `new ${s.digest}` })) });
  await settle();
  expect(host.slide).toHaveBeenCalledTimes(1);
  scope.stop();
  go();
  await settle();
  expect(bitmaps).toBe(0);
  vi.unstubAllGlobals();
});
