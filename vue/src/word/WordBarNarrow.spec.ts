// The bar over the pages in a narrow editor: no control is lost, those without room are in the "more" menu.
import { flushPromises, mount } from "@vue/test-utils";
import type { DisplayList } from "amba-office-render";
import { afterEach, expect, it, vi } from "vitest";
import { defineComponent, h, nextTick, ref } from "vue";
import { bareDocumentPort, noHistory } from "../document/port.testkit";

const drawn = vi.hoisted(() => ({ list: null as unknown }));
vi.mock("amba-office-render", async (orig) => ({ ...(await orig<typeof import("amba-office-render")>()), decodeDisplayList: () => drawn.list as DisplayList }));

import { provideWordPort, WordEditor, type WordHost, type WordPort } from "./index";
import type { ToolbarSetup } from "../tool-tabs";
import { linedPages } from "./wordLines.testkit";
import { fakeContext, fakePlaced } from "./word.testkit";

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

/** The editor over a page of text; `seen`: who asked for the width of what. */
async function openWord(more: object = {}) {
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
  const port = { ...bareDocumentPort("a.docx"), host: () => host, groupMenu: (items: unknown) => items, extras: () => ({ marksFor: () => [], menuItems: () => [], history: noHistory }), ...more } as unknown as WordPort;
  const w = mount(defineComponent({ setup: () => (provideWordPort(port), () => h(WordEditor)) }), { attachTo: document.body });
  for (let i = 0; i < 8; i++) await flushPromises();
  return { w, seen };
}

it("folds what does not fit in a tab, the least used first, at every width", async () => {
  const { w, seen } = await openWord();
  /** Every command of a tab, however narrow: shown, or in its "more" menu, which is a list with names. */
  const reach = async (tab: string, never: string[]) => {
    const bar = w.find(`[data-testid='tool-bar-${tab}']`);
    const ids = (sel: string) => bar.findAll(`${sel} [data-testid^='fb-']`).map((c) => c.attributes("data-testid")!);
    const all = ids(".fb-items");
    for (const width of [900, 700, 500, 300, 200]) {
      seen.get(bar.element)!([{ contentRect: { width } }]);
      await nextTick();
      const inline = ids(".fb-items");
      expect(inline, `${width} px`).toEqual(expect.arrayContaining(never));
      if (inline.length === all.length) continue;
      await bar.find("[data-testid='fb-more']").trigger("click");
      expect([...inline, ...ids(".fb-more-pop")].sort(), `${width} px`).toEqual([...all].sort());
      expect(bar.findAll(".fb-more-pop .fb-name").every((n) => n.text())).toBe(true);
      await bar.find("[data-testid='fb-more']").trigger("click");
    }
    return { all, folded: ids(".fb-items").length < all.length };
  };
  const home = await reach("home", ["fb-undo", "fb-redo", "fb-bold", "fb-italic", "fb-underline"]);
  expect(home.folded).toBe(true);
  expect((await reach("insert", [])).all).toEqual(expect.arrayContaining(["fb-insertTable", "fb-pageBreak", "fb-footnote", "fb-endnote", "fb-comment"]));
  expect((await reach("page", [])).all).toEqual(["fb-pageSetup", "fb-headerFooter"]);
  // Right of the tabs, whatever the tab: find and the page number.
  const open = (id: string) => !w.find(`[data-testid='${id}']`).element.closest("[hidden]");
  for (const tab of ["insert", "page", "view", "home"]) {
    await w.find(`[data-testid='tool-tab-${tab}']`).trigger("click");
    expect(["word-pages-find-open", "word-pages-indicator", "word-edit-state"].map(open), tab).toEqual([true, true, true]);
  }
  w.unmount();
});

it("takes what the host hides, moves and adds", async () => {
  const run = vi.fn();
  const toolbar = ref<ToolbarSetup>({ hide: ["pageSetup"], move: { insertImage: { tab: "home", before: "bold" } }, add: [{ tab: "end", control: { kind: "button", id: "share", icon: "mdi:plus", label: "Share" }, run }] });
  const { w } = await openWord({ toolbar });
  const has = (id: string, where: string) => w.find(`[data-testid='${where}'] [data-testid='fb-${id}']`).exists();
  expect([has("pageSetup", "tool-bar-page"), has("headerFooter", "tool-bar-page"), has("share", "tool-tabs-end")]).toEqual([false, true, true]);
  await w.find("[data-testid='fb-share']").trigger("click");
  expect(run).toHaveBeenCalledOnce();
  toolbar.value = {};
  await nextTick();
  expect([has("pageSetup", "tool-bar-page"), has("share", "tool-tabs-end")]).toEqual([true, false]);
  w.unmount();
});

it("has one [?], right of the tabs, that says how to type and what the open tab does", async () => {
  const { w } = await openWord();
  const tips = () => w.find("[data-testid='office-tool-tabs']").findAll("[data-help]").map((x) => x.attributes("data-help")!);
  expect(tips()).toHaveLength(1);
  expect(tips()[0]).toMatch(/\n\nword_edit_tip$/);
  await w.find("[data-testid='tool-tab-page']").trigger("click");
  expect(tips()).toEqual(["word_edit_tip"]);
  w.unmount();
});
