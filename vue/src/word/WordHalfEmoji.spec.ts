// Half an emoji in a comment or a reply, through the mounted editor: the host gets the text without it.
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import type { DisplayList } from "amba-office-render";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { defineComponent, h } from "vue";
import { bareDocumentPort, noHistory } from "../document/port.testkit";

const drawn = vi.hoisted(() => ({ list: null as unknown }));
vi.mock("amba-office-render", async (orig) => ({ ...(await orig<typeof import("amba-office-render")>()), decodeDisplayList: () => drawn.list as DisplayList }));

import { provideWordPort, WordEditor, type WordHost, type WordPort } from "./index";
import type { DocxComment, DocxPageLayout } from "./types";
import { linedPages } from "./wordLines.testkit";
import { fakeContext, fakePlaced } from "./word.testkit";

const HALF = "\ud83d";
const comment = { id: "1", parent: null, author: "An", initials: "A", date: null, text: "Why?", done: false, start: [0, 0], end: [0, 4] } as DocxComment;
const doc = fakePlaced([{ x: 72, y: 72, w: 468, lines: ["Revenue"] }]);
const written = { fileVersion: "1:100", revisionId: "r1", id: "2" };
const add = vi.fn(async (..._: unknown[]) => written);
const reply = vi.fn(async (..._: unknown[]) => written);
let w: VueWrapper;

async function settle() {
  for (let i = 0; i < 8; i++) {
    await flushPromises();
    await new Promise((r) => setTimeout(r, 0));
  }
}
const by = (id: string) => w.find(`[data-testid='${id}']`);

beforeEach(async () => {
  drawn.list = doc.lists[0];
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(fakeContext().ctx as never);
  const ipc = { layout: vi.fn(async () => ({ ...doc.layout, comments: [comment] })), page: vi.fn(async () => new Uint8Array([0])) };
  const api = linedPages(ipc, () => doc.lists[0], {}) as unknown as Record<"fetchDocxPageLayout" | "fetchDocxPage" | "readDocxRunFormat", (...a: unknown[]) => Promise<never>>;
  const layout = (markup?: boolean): Promise<DocxPageLayout> => api.fetchDocxPageLayout("p", "a", markup);
  const host = {
    layout,
    firstPages: (_: number, markup?: boolean) => layout(markup),
    layoutUpdate: () => Promise.reject(new Error("no updates")),
    page: (n: number, version: string, markup?: boolean, lines?: boolean) => api.fetchDocxPage("p", "a", n, version, markup, lines),
    runFormat: () => api.readDocxRunFormat(),
    checkParagraph: async () => ({ links: [], fields: [] }),
    addComment: add,
    replyComment: reply,
  } as unknown as WordHost;
  const port = { ...bareDocumentPort("a.docx"), host: () => host, groupMenu: (items: unknown) => items, extras: () => ({ marksFor: () => [], menuItems: () => [], history: noHistory }) } as unknown as WordPort;
  w = mount(defineComponent({ setup: () => (provideWordPort(port), () => h(WordEditor)) }), { attachTo: document.body });
  await settle();
  await w.find("[data-comment='1']").trigger("click");
  await settle();
});
afterEach(() => {
  w.unmount();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  add.mockClear();
  reply.mockClear();
});

it("a reply", async () => {
  await by("word-comment-reply-input").setValue(`See${HALF} again\u{1f600}`);
  await by("word-comment-reply-send").trigger("click");
  await settle();
  expect(reply.mock.calls.map((c) => c.slice(0, 2))).toEqual([["1", "See again\u{1f600}"]]);
});

it("a new comment", async () => {
  (w.findComponent(WordEditor).vm as unknown as { comments: { startAdd: () => boolean } }).comments.startAdd();
  await settle();
  await by("word-comment-draft-input").setValue(`See${HALF} again\u{1f600}`);
  await by("word-comment-submit").trigger("click");
  await settle();
  expect(add.mock.calls.map((c) => c[1])).toEqual(["See again\u{1f600}"]);
});
