// The slide view of a host with bars of its own: nothing of the editor but the slide, no write whatever is pressed, and
// the handle for zoom, slides and find. Once with the lock on the port, and once by the parts alone.
import type { DisplayList } from "amba-office-render";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { nextTick, shallowRef } from "vue";
import type { OfficeView, OfficeViewer } from "../document/viewer";
import { pressEverything, runEverything, said, typeEverything, useClipboard } from "../document/viewer.testkit";
import { fakeContext } from "../word/word.testkit";

const decoded = vi.hoisted(() => ({ list: null as DisplayList | null }));
vi.mock("amba-office-render", async (orig) => ({ ...(await orig<typeof import("amba-office-render")>()), decodeDisplayList: () => decoded.list! }));
const lock = vi.hoisted(() => ({ off: false }));
vi.mock("../document/viewer", async (orig) => {
  const real = await orig<typeof import("../document/viewer")>();
  return { ...real, readsOnly: (calls: object, reads: Record<string, true>) => (lock.off ? calls : real.readsOnly(calls, reads)) };
});

import { openDeck, type OpenDeck } from "./editor.testkit";
import { SlideEditor, type DocumentMenuRequest } from "./index";
import { fakeDeck } from "./slides.testkit";

let deck: Awaited<ReturnType<typeof openDeck>> | null = null;
let restore = () => {};
async function open(viewer?: unknown, more: OpenDeck = {}) {
  deck = await openDeck({ table: true, ...more, port: { viewer, ...more.port } });
  const { w, by, settle, calls } = deck;
  const editor = w.findComponent(SlideEditor);
  const root = by("slide-deck-viewer").element;
  const key = async (name: string, held: object = {}) => {
    const down = new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true, ...held });
    root.dispatchEvent(down);
    await settle();
    return down.defaultPrevented;
  };
  const menus = () => (editor.emitted("requestContextMenu") ?? []).map(([m]) => m as DocumentMenuRequest);
  return { ...deck, root, key, menus, writes: () => calls.map(([name]) => name), view: () => (editor.vm as unknown as { view: OfficeView }).view };
}

beforeEach(() => {
  lock.off = false;
  decoded.list = fakeDeck([{ title: "One" }], "1:100").lists[0];
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(() => fakeContext().ctx as never);
});
afterEach(() => {
  restore();
  deck?.w.unmount();
  deck = null;
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

/** Every text, picture, chart and table cell of the first slide, in its middle. */
const places = (viewer: { w: { findComponent: (c: typeof SlideEditor) => { vm: unknown } } }) => {
  const { layout } = viewer.w.findComponent(SlideEditor).vm as { layout: { slides: { shapes: { rect: { x: number; y: number; w: number; h: number } }[] }[] } };
  return layout.slides[0].shapes.map(({ rect }) => [rect.x + 14, rect.y + 10] as const);
};

describe.each([["with the lock", false], ["by its parts alone", true]])("a deck only shown, %s", (_, off) => {
  it("is not written, whatever is pressed, typed or picked", async () => {
    lock.off = off;
    ({ restore } = useClipboard(async () => {}));
    const e = await open({ navigator: true });
    expect(places(e).length).toBeGreaterThan(3);
    for (const [x, y] of places(e)) {
      await e.pick(x, y);
      await typeEverything(e.root, e.settle);
      await pressEverything(e.root, e.settle);
      e.view().parts.go(0);
      await e.edit(x, y);
      await typeEverything(e.root, e.settle);
      e.by("slides-main").element.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, button: 2, clientX: x, clientY: y }));
    }
    for (const thumb of e.root.querySelectorAll(".sdv-thumb")) for (const type of ["click", "dblclick", "contextmenu"]) thumb.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true }));
    for (const button of e.root.querySelectorAll("button")) button.click();
    await e.settle();
    expect(await runEverything(e.menus(), e.settle)).toEqual(["copy"]);
    expect(e.writes()).toEqual([]);
  });
});

it("the same keys write in an editor", async () => {
  const e = await open();
  await e.pick(...places(e)[0]);
  await pressEverything(e.root, e.settle);
  expect(e.writes().length).toBeGreaterThan(0);
});

describe("what a viewer shows", () => {
  const parts = () => ["[data-testid='slides-thumbs']", "[data-testid='slides-notes']", "[data-tool-tab]"].map((part) => deck!.w.find(part).exists());
  it("is the slide, with the strip only when the host asks for it", async () => {
    await open();
    expect(parts()).toEqual([true, true, true]);
    deck!.w.unmount();
    const viewer = shallowRef<OfficeViewer>(true);
    const e = await open(viewer);
    expect(parts()).toEqual([false, false, false]);
    expect(e.root.children).toHaveLength(1);
    viewer.value = { navigator: true };
    await nextTick();
    expect(parts()).toEqual([true, false, false]);
  });

  it("leaves \u2318F to the host; the keys go through the slides, zoom and copy", async () => {
    const copied: string[] = [];
    ({ restore } = useClipboard(async (text) => void copied.push(text)));
    const e = await open(true);
    expect([await e.key("f", { metaKey: true }), await e.key("f", { ctrlKey: true })]).toEqual([false, false]);
    expect(e.w.find("input").exists()).toBe(false);
    await e.key("ArrowRight");
    expect(e.view().parts.current).toBe(1);
    await e.key("End");
    expect(e.view().parts.current).toBe(2);
    await e.key("+", { metaKey: true });
    expect(e.view().zoom.fitted).toBe(false);
    await e.key("Home");
    const [x, y] = places(e)[0];
    await e.pick(x, y);
    await e.pick(x, y);
    await e.key("c", { metaKey: true });
    expect(copied).toEqual(["One"]);
  });

  it("says when the clipboard does not take a copy", async () => {
    ({ restore } = useClipboard(() => Promise.reject(new Error("no"))));
    vi.spyOn(console, "error").mockImplementation(() => {});
    const e = await open(true);
    e.by("slides-main").element.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, button: 2 }));
    expect(e.by("viewer-notice").exists()).toBe(false);
    await runEverything(e.menus(), e.settle);
    expect(e.by("viewer-notice").text()).toBe("office_kept_copy_failed");
  });
});

describe("the handle", () => {
  it.each([true, false])("says that a slide cannot be read (viewer: %s)", async (viewer) => {
    deck = await openDeck({ slides: [{ title: "One" }, { title: "", unreadable: true }], port: { viewer } });
    const notice = () => deck!.w.find("[data-testid='viewer-notice']");
    expect(notice().exists()).toBe(false);
    const { view } = deck.w.findComponent(SlideEditor).vm as unknown as { view: OfficeView };
    view.parts.go(1);
    await deck.settle();
    expect(notice().text()).toBe("slides_unreadable");
  });

  it("tells and sets the zoom and the slide", async () => {
    const e = await open(true);
    const heard = vi.fn();
    e.view().onChange(heard);
    const { percent } = e.view().zoom;
    expect(said(e.view())).toEqual({ kind: "slides", percent, fitted: true, count: 3, current: 0, names: ["One", "Two", "Three"], query: "", found: 0, more: false, at: -1, options: null });
    e.view().zoom.set(150);
    expect([e.view().zoom.percent, e.view().zoom.fitted]).toEqual([150, false]);
    e.view().zoom.step(-1);
    expect(e.view().zoom.percent).toBeLessThan(150);
    e.view().zoom.fit!();
    expect([e.view().zoom.percent, e.view().zoom.fitted]).toEqual([percent, true]);
    expect(heard).not.toHaveBeenCalled();
    e.view().parts.go(99);
    expect(e.view().parts.current).toBe(2);
    await e.settle();
    expect(heard).toHaveBeenCalledTimes(1);
  });

  it("finds without a bar, and shows the slide of each hit", async () => {
    const e = await open(true, { slides: [{ title: "One" }, { title: "Two plans" }, { title: "Plan three" }] });
    const { find, parts } = e.view();
    find.search("plan");
    await e.settle();
    expect([find.query, find.count, find.current, parts.current]).toEqual(["plan", 2, 0, 1]);
    find.next();
    expect([find.current, parts.current]).toEqual([1, 2]);
    find.previous();
    expect([find.current, parts.current]).toEqual([0, 1]);
    expect(e.w.find("input").exists()).toBe(false);
    find.clear();
    expect([find.query, find.count, find.current]).toEqual(["", 0, -1]);
  });
});
