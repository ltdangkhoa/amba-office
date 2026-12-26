// The bar over the pages in a narrow editor: no control is lost, those without room are in the "more" menu.
import { flushPromises, mount } from "@vue/test-utils";
import type { DisplayList } from "amba-office-render";
import { afterEach, expect, it, vi } from "vitest";
import { defineComponent, h, nextTick } from "vue";
import { bareDocumentPort, noHistory } from "../document/port.testkit";

const drawn = vi.hoisted(() => ({ list: null as unknown }));
vi.mock("amba-office-render", async (orig) => ({ ...(await orig<typeof import("amba-office-render")>()), decodeDisplayList: () => drawn.list as DisplayList }));

import { provideWordPort, WordEditor, type WordHost, type WordPort } from "./index";
import { linedPages } from "./wordLines.testkit";
import { fakeContext, fakePlaced } from "./word.testkit";

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it("folds what does not fit, from the right end, at every width", async () => {
  const doc = fakePlaced([{ x: 72, y: 72, w: 468, lines: ["Revenue"] }]);
  drawn.list = doc.lists[0];
  const seen = new Map<Element, (e: unknown[]) => void>();
  vi.stubGlobal("ResizeObserver", class {
    constructor(private cb: (e: unknown[]) => void) {}
    observe(el: Element) {
      seen.set(el, this.cb);
    }
    unobserve() {}
    disconnect() {}
  });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(fakeContext().ctx as never);
  const api = linedPages({ layout: vi.fn(async () => doc.layout), page: vi.fn(async () => new Uint8Array([0])) }, () => doc.lists[0], {}) as unknown as Record<string, (...a: unknown[]) => Promise<never>>;
  const layout = (markup?: boolean) => api.fetchDocxPageLayout("p", "a", markup);
  const host = {
    layout, firstPages: (_: number, markup?: boolean) => layout(markup), layoutUpdate: () => Promise.reject(new Error("no updates")),
    page: (...a: unknown[]) => api.fetchDocxPage("p", "a", ...a), runFormat: () => api.readDocxRunFormat(), checkParagraph: async () => ({ links: [], fields: [] }),
  } as unknown as WordHost;
  const port = { ...bareDocumentPort("a.docx"), host: () => host, groupMenu: (items: unknown) => items, extras: () => ({ marksFor: () => [], menuItems: () => [], history: noHistory }) } as unknown as WordPort;
  const w = mount(defineComponent({ setup: () => (provideWordPort(port), () => h(WordEditor)) }), { attachTo: document.body });
  for (let i = 0; i < 8; i++) await flushPromises();
  const bar = w.find("[data-testid='office-format-bar']");
  const ids = (sel: string) => bar.findAll(`${sel} > * [data-testid^='fb-'], ${sel} > [data-testid^='fb-']`).map((c) => c.attributes("data-testid")!).filter((id) => id !== "fb-more");
  const all = ids(".fb-items");
  expect(all).toEqual(expect.arrayContaining(["fb-bold", "fb-pageBreak", "fb-pageSetup", "fb-headerFooter"]));
  for (const width of [900, 700, 500, 300]) {
    seen.get(bar.element)!([{ contentRect: { width } }]);
    await nextTick();
    const inline = ids(".fb-items");
    if (inline.length < all.length) {
      await bar.find("[data-testid='fb-more']").trigger("click");
      expect([...inline, ...ids(".fb-more-pop")], `${width} px`).toEqual(all);
      await bar.find("[data-testid='fb-more']").trigger("click");
    }
  }
  expect(ids(".fb-items").length).toBeLessThan(all.length);
  w.unmount();
});
