// The keys the slide view shows are those of the person's system: the shape menu, and the tooltip of Find.
import { mount } from "@vue/test-utils";
import type { DisplayList } from "amba-office-render";
import { afterEach, expect, it, vi } from "vitest";
import { defineComponent, h, ref } from "vue";
import { bareDocumentPort, noHistory } from "../document/port.testkit";

const drawn = vi.hoisted(() => ({ list: null as unknown }));
vi.mock("amba-office-render", async (orig) => ({ ...(await orig<typeof import("amba-office-render")>()), decodeDisplayList: () => drawn.list as DisplayList }));

import { provideSlidePort, SlideEditor, type SlideHost, type SlidePort } from "./index";
import { shapeClipboard, useSlideArrange } from "./useSlideArrange";
import { fakeContext } from "../word/word.testkit";
import { fakeDeck } from "./slides.testkit";

afterEach(() => {
  shapeClipboard.value = null;
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const SYSTEMS = [["MacIntel", "⌘"], ["Win32", "Ctrl+"], ["Linux x86_64", "Ctrl+"]];

it.each(SYSTEMS)("the shape menu on %s", (platform, mod) => {
  vi.spyOn(navigator, "platform", "get").mockReturnValue(platform);
  shapeClipboard.value = { file: "a.pptx", slide: 0, ids: [2], cut: false, pastes: 0 };
  const shape = { id: "2", element: "shape" };
  const arrange = useSlideArrange({ shapes: () => [shape], edits: { canEdit: ref(true) }, t: (k: string) => k } as unknown as Parameters<typeof useSlideArrange>[0]);
  const keys = arrange.menuItems(shape as unknown as Parameters<typeof arrange.menuItems>[0]).filter((i) => i.shortcut).map((i) => [i.id, i.shortcut]);
  expect(keys).toEqual([["shape-copy", `${mod}C`], ["shape-cut", `${mod}X`], ["shape-paste", `${mod}V`]]);
});

it.each(SYSTEMS)("the tooltip of Find on %s", async (platform, mod) => {
  vi.spyOn(navigator, "platform", "get").mockReturnValue(platform);
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(() => fakeContext().ctx as never);
  const deck = fakeDeck([{ title: "One" }], "1:100");
  drawn.list = deck.lists[0];
  const host = { layout: async () => deck.layout, slide: async () => new Uint8Array([0]), layouts: async () => ({ layouts: [], slideLayouts: [] }) } as unknown as SlideHost;
  const port = { ...bareDocumentPort("a.pptx"), host: () => host, locale: () => "en", refusalText: () => null, drop: null, extras: () => ({ marks: ref([]), flashedSlides: ref([]), menuItems: () => [], history: noHistory }) } as unknown as SlidePort;
  const w = mount(defineComponent({ setup: () => (provideSlidePort(port), () => h(SlideEditor)) }), { attachTo: document.body });
  await vi.waitFor(() => expect(w.find("[data-testid='slides-find-open']").attributes("title")).toBe(`canvas_menu_find (${mod}F)`));
  w.unmount();
});
