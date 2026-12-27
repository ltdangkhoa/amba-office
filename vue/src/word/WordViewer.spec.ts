// The Word view of a host with bars of its own: nothing of the editor but the pages, no write whatever is pressed, and
// the handle for zoom, pages and find. Once with the lock on the port, and once by the parts alone.
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import type { DisplayList } from "amba-office-render";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { defineComponent, h, nextTick, shallowRef } from "vue";
import { bareDocumentPort, noHistory } from "../document/port.testkit";
import type { OfficeView, OfficeViewer } from "../document/viewer";
import { pressEverything, runEverything, said, typeEverything, useClipboard } from "../document/viewer.testkit";

const decoded = vi.hoisted(() => ({ lists: new Map<string, DisplayList>() }));
vi.mock("amba-office-render", async (orig) => ({ ...(await orig<typeof import("amba-office-render")>()), decodeDisplayList: (bytes: Uint8Array) => decoded.lists.get(`${bytes[0]}`)! }));
const lock = vi.hoisted(() => ({ off: false }));
vi.mock("../document/viewer", async (orig) => {
  const real = await orig<typeof import("../document/viewer")>();
  return { ...real, readsOnly: (calls: object, reads: Record<string, true>) => (lock.off ? calls : real.readsOnly(calls, reads)) };
});

import { provideWordPort, WordEditor, type WordHost, type WordMenuRequest, type WordPort } from "./index";
import { WORD_READS } from "./port";
import { CHAR_W, fakeContext, fakeDocument, fakeReport, type FakeParagraph } from "./word.testkit";
import { linedPages } from "./wordLines.testkit";

let w: VueWrapper | null = null;
const writes: string[] = [];
const by = (id: string) => w!.find(`[data-testid='${id}']`);
const settle = async () => {
  for (let i = 0; i < 6; i++) {
    await flushPromises();
    await new Promise((r) => setTimeout(r, 0));
  }
};

/** Every call that is no read counts as a write. */
function hostOf(paras: FakeParagraph[], comments: object[]): WordHost {
  const doc = fakeDocument(paras);
  doc.lists.forEach((l, i) => decoded.lists.set(`${i}`, l));
  const ipc = { layout: vi.fn(async () => ({ ...doc.layout, comments })), page: vi.fn(async (_p: string, _f: string, page: number) => new Uint8Array([page])) };
  const api = linedPages(ipc, (b) => decoded.lists.get(`${b[0]}`), {}) as unknown as Record<string, (...a: unknown[]) => Promise<never>>;
  const reads: Record<string, unknown> = {
    layout: (markup?: boolean) => api.fetchDocxPageLayout("p", "a", markup),
    firstPages: (_: number, markup?: boolean) => api.fetchDocxPageLayout("p", "a", markup),
    layoutUpdate: () => Promise.reject(new Error("no updates")),
    page: (...a: unknown[]) => api.fetchDocxPage("p", "a", ...a),
    step: (...a: unknown[]) => api.stepDocx("p", "a", ...a),
    runFormat: async () => ({ font: "Carlito", size: 11, bold: false, styles: [], list: "none", listLevel: null }),
    checkParagraph: async () => ({ links: [] }),
    checkRange: async () => ({ text: "" }),
  };
  return new Proxy(reads, {
    get: (all, name: string) => (name in WORD_READS ? all[name] : async () => (writes.push(name), { fileVersion: "1:100", revisionId: "r", text: "" })),
  }) as unknown as WordHost;
}

interface Exposed {
  view: OfficeView;
  scale: number;
}
async function open(o: { viewer?: WordPort["viewer"]; paras?: FakeParagraph[]; legacy?: boolean; load?: () => string } = {}) {
  const host = hostOf(o.paras ?? [{ text: "First line of it" }, { text: "Second LINE" }, { text: "Third" }], [{ id: "c1", author: "Ann", initials: "A", date: null, text: "why?", done: false, start: [0, 0], end: [0, 5] }]);
  const port = {
    ...bareDocumentPort("a.docx"), host: () => host, groupMenu: (items: unknown[]) => items, viewer: o.viewer,
    extras: () => ({ marksFor: () => [], menuItems: () => [], history: noHistory }),
  } as unknown as WordPort;
  w = mount(defineComponent({ setup: () => (provideWordPort(port), () => h(WordEditor, { legacy: o.legacy })) }), { attachTo: document.body });
  await settle();
  const editor = w.findComponent(WordEditor);
  const vm = editor.vm as unknown as Exposed;
  const root = by("word-pages-viewer").element;
  /** A press on letter `index` of a line of the first page. */
  const press = async (line: number, index: number, type = "pointerdown", more: object = {}) => {
    const at = { clientX: (72 + index * CHAR_W + 1) * vm.scale, clientY: (72 + 18 * line + 9) * vm.scale, bubbles: true, cancelable: true, button: 0, ...more };
    w!.find(".wpv-page[data-page='0']").element.dispatchEvent(new MouseEvent(type, at));
    window.dispatchEvent(new MouseEvent("pointerup", at));
    await settle();
  };
  const menus = () => (editor.emitted("requestContextMenu") ?? []).map(([m]) => m as WordMenuRequest);
  return { editor, view: () => vm.view, root, press, menus };
}
let restore = () => {};
const clipboard = (writeText: (text: string) => Promise<void>) => void ({ restore } = useClipboard(writeText));

beforeEach(() => {
  writes.length = 0;
  lock.off = false;
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(() => fakeContext().ctx as never);
  vi.stubGlobal("requestAnimationFrame", (fn: FrameRequestCallback) => (fn(0), 1));
});
afterEach(() => {
  restore();
  w?.unmount();
  w = null;
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe.each([["with the lock", false], ["by its parts alone", true]])("a Word file only shown, %s", (_, off) => {
  it("is not written, whatever is pressed, typed or picked", async () => {
    lock.off = off;
    clipboard(async () => {});
    const e = await open({ viewer: true });
    for (const select of [async () => {}, () => e.press(0, 3), async () => (await e.press(1, 0), await e.press(1, 6, "pointerdown", { shiftKey: true }))]) {
      await select();
      await typeEverything(e.root, settle);
      await pressEverything(e.root, settle);
      await select();
      await e.press(1, 2, "dblclick");
      await e.press(1, 2, "contextmenu", { button: 2 });
    }
    await by("word-comment-card").trigger("click");
    await by("word-comment-menu").trigger("click");
    expect(await runEverything(e.menus(), settle)).toEqual(["copy", "select-all"]);
    expect(writes).toEqual([]);
  });
});

it("the same keys write in an editor", async () => {
  const e = await open();
  await e.press(0, 3);
  await typeEverything(e.root, settle);
  await vi.waitFor(() => expect(writes.length).toBeGreaterThan(0), 3000);
});

describe("what a viewer shows", () => {
  const parts = () => ["[data-testid='word-type-input']", "[data-testid='word-legacy-banner']", "[data-tool-tab]"].map((part) => w!.find(part).exists());
  it("is the pages: no bar, no banner, no field for keys", async () => {
    await open({ legacy: true });
    expect(parts()).toEqual([true, true, true]);
    w!.unmount();
    const e = await open({ viewer: true, legacy: true });
    expect(parts()).toEqual([false, false, false]);
    expect([...e.root.children].map((c) => c.className)).toEqual(["ao:flex ao:grow ao:min-h-0"]);
  });

  it("is the side panel too with `navigator`, which may change", async () => {
    const viewer = shallowRef<OfficeViewer>({ navigator: true });
    const e = await open({ viewer });
    const before = e.root.querySelectorAll(".wpv-page").length;
    const side = () => e.root.querySelector(".wpv-body")!.previousElementSibling;
    expect([side() !== null, before]).toEqual([true, 1]);
    viewer.value = true;
    await nextTick();
    expect(side()).toBeNull();
  });

  it("leaves \u2318F and replace to the host, and zooms, selects and copies by key", async () => {
    const copied: string[] = [];
    clipboard(async (text) => void copied.push(text));
    const e = await open({ viewer: true });
    const press = async (key: string, held: object) => {
      const down = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...held });
      e.root.dispatchEvent(down);
      await settle();
      return down.defaultPrevented;
    };
    for (const held of [{ metaKey: true }, { ctrlKey: true }]) expect(await press("f", held)).toBe(false);
    expect([await press("h", { ctrlKey: true }), await press("H", { metaKey: true, shiftKey: true })]).toEqual([false, false]);
    expect(e.view().zoom.fitted).toBe(true);
    expect(await press("+", { metaKey: true })).toBe(true);
    expect(e.view().zoom.fitted).toBe(false);
    await press("a", { metaKey: true });
    await press("c", { metaKey: true });
    expect(copied.join()).toContain("Second LINE");
    await e.press(0, 0);
    await press("ArrowRight", { shiftKey: true });
    await press("c", { metaKey: true });
    expect(copied[copied.length - 1]).toBe("F");
  });

  it("says when the clipboard does not take a copy, and nothing about edits", async () => {
    clipboard(() => Promise.reject(new Error("no")));
    vi.spyOn(console, "error").mockImplementation(() => {});
    const e = await open({ viewer: true });
    await e.press(1, 0);
    await typeEverything(e.root, settle);
    expect(by("viewer-notice").exists()).toBe(false);
    await e.press(1, 2, "dblclick");
    e.root.dispatchEvent(new KeyboardEvent("keydown", { key: "a", metaKey: true, bubbles: true }));
    e.root.dispatchEvent(new KeyboardEvent("keydown", { key: "c", metaKey: true, bubbles: true }));
    await settle();
    expect(by("viewer-notice").text()).toBe("office_kept_copy_failed");
  });
});

describe("the handle", () => {
  it("tells and sets the zoom and the page", async () => {
    const e = await open({ viewer: true, paras: fakeReport(4) });
    const heard = vi.fn();
    const stop = e.view().onChange(heard);
    expect(said(e.view())).toEqual({ kind: "word", percent: 92, fitted: true, count: 4, current: 0, names: ["1", "2", "3", "4"], query: "", found: 0, more: false, at: -1, options: { matchCase: false, wholeWord: false } });
    e.view().zoom.set(150);
    expect([e.view().zoom.percent, e.view().zoom.fitted]).toEqual([150, false]);
    e.view().zoom.step(1);
    expect(e.view().zoom.percent).toBe(175);
    e.view().zoom.fit!();
    expect(e.view().zoom.percent).toBe(92);
    await settle();
    e.view().parts.go(2);
    expect(e.view().parts.current).toBe(2);
    e.view().parts.go(99);
    expect(e.view().parts.current).toBe(3);
    await settle();
    expect(heard).toHaveBeenCalled();
    const before = heard.mock.calls.length;
    stop();
    e.view().parts.go(0);
    await settle();
    expect(heard).toHaveBeenCalledTimes(before);
  });

  it("finds without a bar: the first hit, on and back, with the options of Word, until it is cleared", async () => {
    const e = await open({ viewer: true });
    const { find } = e.view();
    find.search("line");
    await settle();
    expect(said(e.view())).toMatchObject({ query: "line", found: 2, at: 0 });
    find.next();
    expect(find.current).toBe(1);
    find.next();
    find.previous();
    expect(find.current).toBe(1);
    find.search("line", { matchCase: true });
    await settle();
    expect([find.count, find.options]).toEqual([1, { matchCase: true, wholeWord: false }]);
    find.clear();
    await settle();
    expect([find.query, find.count, find.current]).toEqual(["", 0, -1]);
    expect(e.root.querySelector("input")).toBeNull();
  });
});
