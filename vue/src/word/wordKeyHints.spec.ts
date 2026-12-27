// The tooltip of Find in the Word view names the key of the person's system.
import { mount } from "@vue/test-utils";
import type { DisplayList } from "amba-office-render";
import { afterEach, expect, it, vi } from "vitest";
import { defineComponent, h } from "vue";
import { bareDocumentPort, noHistory } from "../document/port.testkit";

const drawn = vi.hoisted(() => ({ list: null as unknown }));
vi.mock("amba-office-render", async (orig) => ({ ...(await orig<typeof import("amba-office-render")>()), decodeDisplayList: () => drawn.list as DisplayList }));

import { provideWordPort, WordEditor, type WordHost, type WordPort } from "./index";
import { fakeContext, fakePlaced } from "./word.testkit";

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it.each([["MacIntel", "⌘"], ["Win32", "Ctrl+"], ["Linux x86_64", "Ctrl+"]])("Find on %s", async (platform, mod) => {
  vi.spyOn(navigator, "platform", "get").mockReturnValue(platform);
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(fakeContext().ctx as never);
  const doc = fakePlaced([{ x: 72, y: 72, w: 468, lines: ["Revenue"] }]);
  drawn.list = doc.lists[0];
  const host = { layout: async () => doc.layout, firstPages: async () => doc.layout, page: async () => new Uint8Array([0]) } as unknown as WordHost;
  const port = { ...bareDocumentPort("a.docx"), host: () => host, groupMenu: (items: unknown) => items, extras: () => ({ marksFor: () => [], menuItems: () => [], history: noHistory }) } as unknown as WordPort;
  const w = mount(defineComponent({ setup: () => (provideWordPort(port), () => h(WordEditor)) }), { attachTo: document.body });
  await vi.waitFor(() => expect(w.find("[data-testid='word-pages-find-open']").attributes("title")).toBe(`canvas_menu_find (${mod}F)`));
  w.unmount();
});
