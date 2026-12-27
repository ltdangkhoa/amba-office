// @vitest-environment jsdom
// The editor of a long deck while only its first slides are read: they are shown, and nothing is changed yet.
import type { DisplayList } from "amba-office-render";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { fakeContext } from "../word/word.testkit";

const decoded = vi.hoisted(() => ({ list: null as DisplayList | null }));
vi.mock("amba-office-render", async (orig) => ({ ...(await orig<typeof import("amba-office-render")>()), decodeDisplayList: () => decoded.list! }));

import { openDeck } from "./editor.testkit";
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
