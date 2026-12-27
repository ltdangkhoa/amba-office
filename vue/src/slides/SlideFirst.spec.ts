// @vitest-environment jsdom
// The editor of a long deck while only its first slides are read: they are shown, and nothing is changed yet.
import type { DisplayList } from "amba-office-render";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { nextTick, reactive } from "vue";
import { fakeContext } from "../word/word.testkit";

const decoded = vi.hoisted(() => ({ list: null as DisplayList | null }));
vi.mock("amba-office-render", async (orig) => ({ ...(await orig<typeof import("amba-office-render")>()), decodeDisplayList: () => decoded.list! }));

import type { OfficeView } from "../document/viewer";
import { openDeck } from "./editor.testkit";
import { SlideEditor } from "./index";
import { fakeDeck, fakeReport } from "./slides.testkit";
import type { PptxSlideLayout } from "./types";

let deck: Awaited<ReturnType<typeof openDeck>> | null = null;
beforeEach(() => {
  decoded.list = fakeDeck([{ title: "One" }], "1:100").lists[0];
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(() => fakeContext().ctx as never);
});
afterEach(() => {
  deck?.w.unmount();
  deck = null;
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it("shows the first slides of a long deck, and edits once all are there", async () => {
  const whole = fakeDeck(fakeReport(6)).layout;
  let answer!: (l: PptxSlideLayout) => void;
  const host = {
    firstSlides: async () => ({ ...whole, slideCount: 3, slides: whole.slides.slice(0, 3), texts: whole.texts.filter((t) => t.slide < 3), partial: 6 }),
    layout: () => new Promise<PptxSlideLayout>((r) => (answer = r)),
  };
  deck = await openDeck({ host });
  const { w, by, settle, calls } = deck;
  expect(w.text()).toContain("6");
  expect(by("slides-main").exists()).toBe(true);
  // Not the badge of a file that somebody else has.
  expect([by("slides-readonly").exists(), by("slides-locked").exists()]).toEqual([false, false]);
  const notes = () => w.find<HTMLTextAreaElement>("[data-testid='slides-notes'] textarea").element;
  expect(notes().readOnly || notes().disabled).toBe(true);
  const press = async (key: string) => {
    by("slide-deck-viewer").element.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
    await settle();
  };
  const { rect } = whole.slides[0].shapes[0];
  await deck.pick(rect.x + 10, rect.y + 10);
  await press("Delete");
  expect(calls).toEqual([]);

  answer(whole);
  await settle();
  expect(notes().readOnly || notes().disabled).toBe(false);
  await deck.pick(rect.x + 10, rect.y + 10);
  await press("Delete");
  expect(calls.map(([name]) => name)).toEqual(["deleteShape"]);
});

describe("what is asked for beyond the first slides", () => {
  /** Six slides; the first three are there until `rest`. */
  async function open(o: { props?: object; words?: string[]; port?: object } = {}) {
    const whole = fakeDeck((o.words ?? ["a", "b", "c", "d", "e", "f"]).map((title) => ({ title }))).layout;
    let answer!: (l: PptxSlideLayout) => void;
    const slides: number[] = [];
    const host = {
      firstSlides: async () => ({ ...whole, slideCount: 3, slides: whole.slides.slice(0, 3), texts: whole.texts.filter((t) => t.slide < 3), partial: 6 }),
      layout: () => new Promise<PptxSlideLayout>((r) => (answer = r)),
      slide: async (slide: number) => (slides.push(slide), new Uint8Array([0])),
    };
    const results: string[] = [];
    const props = reactive<Record<string, unknown>>({ onTargetResult: (r: string) => results.push(r), ...o.props });
    deck = await openDeck({ host, props, port: { viewer: true, ...o.port } });
    const editor = deck.w.findComponent(SlideEditor);
    return {
      ...deck, results, slides, props,
      indexes: () => (editor.emitted("update:slideIndex") ?? []).flat(),
      view: (editor.vm as unknown as { view: OfficeView }).view,
      rest: async () => (answer(whole), deck!.settle()),
    };
  }

  it("a slide is shown once it is there, and drawn before", async () => {
    const e = await open();
    e.view.parts.go(4);
    await e.settle();
    expect([e.view.parts.current, e.indexes()]).toEqual([0, []]);
    await e.rest();
    expect([e.view.parts.current, e.indexes()]).toEqual([4, [4]]);
    // With the slide shown, ahead of its neighbours.
    expect(e.slides.indexOf(4)).toBeLessThan(e.slides.indexOf(5));
  });

  it("the last slide asked for counts, also when it is there already", async () => {
    const e = await open();
    e.view.parts.go(4);
    e.view.parts.go(1);
    await e.rest();
    expect(e.view.parts.current).toBe(1);
  });

  it("End goes to the end of the whole deck", async () => {
    const e = await open();
    e.by("slide-deck-viewer").element.dispatchEvent(new KeyboardEvent("keydown", { key: "End", bubbles: true, cancelable: true }));
    await e.rest();
    expect(e.view.parts.current).toBe(5);
  });

  it.each([
    ["a slide", { kind: "slide", slide: 5 }, 4],
    ["a text", { kind: "quote", quote: "f" }, 5],
  ])("the place of %s is answered for when all slides are there", async (_, target, at) => {
    const e = await open({ props: { target } });
    expect(e.results).toEqual([]);
    await e.rest();
    expect([e.results, e.view.parts.current]).toEqual([["found"], at]);
  });

  it("a place that is nowhere is said so once, after all slides", async () => {
    const e = await open({ props: { target: { kind: "slide", slide: 9 } } });
    expect(e.results).toEqual([]);
    await e.rest();
    expect(e.results).toEqual(["not_found"]);
  });

  it("a place among the first slides is answered once, and the rest does not take the person back to it", async () => {
    const e = await open({ props: { target: { kind: "slide", slide: 2 } } });
    expect([e.results, e.view.parts.current]).toEqual([["found"], 1]);
    e.view.parts.go(2);
    await e.rest();
    expect([e.results, e.view.parts.current]).toEqual([["found"], 2]);
  });

  it("a slide asked for after a place that waits is the one shown", async () => {
    const e = await open({ props: { target: { kind: "slide", slide: 5 } } });
    e.view.parts.go(3);
    await e.rest();
    expect([e.results, e.view.parts.current]).toEqual([["found"], 3]);
  });

  it("find says that there may be more, and shows the first hit when it comes", async () => {
    const e = await open({ words: ["a", "b", "c", "plan", "e", "plan"] });
    const { find, parts } = e.view;
    const now = () => [find.count, find.more, find.current, parts.current];
    find.search("plan");
    await e.settle();
    expect(now()).toEqual([0, true, -1, 0]);
    await e.rest();
    expect(now()).toEqual([2, false, 0, 3]);
    find.search("nothing");
    await nextTick();
    expect(find.more).toBe(false);
  });

  it("find stays at the hit it is at when others come", async () => {
    const e = await open({ words: ["a", "plan", "plan", "plan", "e", "f"], port: { viewer: undefined } });
    const { find, parts } = e.view;
    find.search("plan");
    await e.settle();
    find.next();
    await e.settle();
    const count = () => e.by("slides-find-count").text();
    expect([find.current, find.more, parts.current, count()]).toEqual([1, true, 2, "2/2+"]);
    await e.rest();
    expect([find.current, find.more, parts.current, count()]).toEqual([1, false, 2, "2/3"]);
  });
});
