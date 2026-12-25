// Half an emoji in the notes of a slide, through the mounted editor: the host gets the text without it.
import { flushPromises, mount } from "@vue/test-utils";
import type { DisplayList } from "amba-office-render";
import { afterEach, expect, it, vi } from "vitest";
import { defineComponent, h, ref } from "vue";
import { bareDocumentPort, noHistory } from "../document/port.testkit";

const drawn = vi.hoisted(() => ({ list: null as unknown }));
vi.mock("amba-office-render", async (orig) => ({ ...(await orig<typeof import("amba-office-render")>()), decodeDisplayList: () => drawn.list as DisplayList }));

import { provideSlidePort, SlideEditor, type SlideHost, type SlidePort } from "./index";
import { fakeContext } from "../word/word.testkit";
import { fakeDeck } from "./slides.testkit";

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it("the notes of a slide are written without the half", async () => {
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(() => fakeContext().ctx as never);
  let [notes, version] = ["First", 1];
  const deck = () => fakeDeck([{ title: "One", notes }], `${version}:100`);
  drawn.list = deck().lists[0];
  const setNotes = vi.fn(async (_slide: number, text: string, _base: string) => {
    [notes, version] = [text, version + 1];
    return { fileVersion: `${version}:100`, revisionId: "r1" };
  });
  const host = {
    layout: async () => deck().layout,
    slide: async () => new Uint8Array([0]),
    layouts: async () => ({ layouts: [], slideLayouts: [] }),
    setNotes,
  } as unknown as SlideHost;
  const port = { ...bareDocumentPort("a.pptx"), host: () => host, locale: () => "en", refusalText: () => null, drop: null, extras: () => ({ marks: ref([]), flashedSlides: ref([]), menuItems: () => [], history: noHistory }) } as unknown as SlidePort;
  const w = mount(defineComponent({ setup: () => (provideSlidePort(port), () => h(SlideEditor)) }), { attachTo: document.body });
  const area = () => w.find<HTMLTextAreaElement>("[data-testid='slides-notes-input']");
  await vi.waitFor(() => expect(area().exists()).toBe(true));
  await area().setValue("Say\ud83d this\u{1f600}");
  await vi.waitFor(() => expect(setNotes).toHaveBeenCalled(), 3000);
  await flushPromises();
  // Saved is saved: what the box had more than the file is not sent again.
  await new Promise((r) => setTimeout(r, 600));
  expect(setNotes.mock.calls).toEqual([[1, "Say this\u{1f600}", "1:100"]]);
  w.unmount();
});
