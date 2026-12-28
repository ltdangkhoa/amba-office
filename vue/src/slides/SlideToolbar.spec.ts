// The slide toolbar in the mounted editor: which command is in which tab, that typing goes on over a press on the bar,
// what comes and goes with the selection, and that no command is lost in a narrow window.
import type { DisplayList } from "amba-office-render";
import { afterEach, describe, expect, it, vi } from "vitest";
import { h, nextTick, ref } from "vue";
import type { ToolbarSetup } from "../tool-tabs";

vi.mock("amba-office-render", async (orig) => ({ ...(await orig<typeof import("amba-office-render")>()), decodeDisplayList: () => ({ version: 2, width: 960, height: 540, fonts: [], images: [], items: [], regions: [] }) as DisplayList }));

import { fakeContext } from "../word/word.testkit";
import { SlideEditor } from "./index";
import { openDeck, type OpenDeck } from "./editor.testkit";

let deck: Awaited<ReturnType<typeof openDeck>>;
const open = async (o: OpenDeck = {}) => {
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(() => fakeContext().ctx as never);
  deck = await openDeck({ ...o, port: { PicturePicker: () => h("i", { "data-testid": "picker" }), ...o.port } });
};
afterEach(() => {
  deck.w.unmount();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

/** The tabs, each with the test ids of its commands. */
const shown = () => deck.w.findAll("[data-tool-tab]").map((p) => `${p.attributes("data-tool-tab")}: ${p.findAll(".fb-items button, .fb-items input").map((c) => (c.attributes("data-testid") ?? "?").replace(/^(fb|slides)-/, "")).join(" ")}`);
const typingIn = () => deck.input().exists() && document.activeElement === deck.input().element;
const TITLE = [80, 55] as const;
const PICTURE = [700, 300] as const;

describe("the tabs of the slide toolbar", () => {
  it("have every command", async () => {
    await open({ props: { pdfExport: true } });
    expect(shown()).toEqual([
      "home: undo redo font sizeDown size sizeUp bold italic underline strike fontColor align:left align:center align:right align:justify bullets indentLess indentMore",
      "insert: insert-picture insert-table insert-chart add-textbox",
      "slide: slideAdd slideDuplicate slideDelete slideUp slideDown slideLayout",
      "view: thumbs-toggle notes-toggle copy export-pdf export-pdf-options",
    ]);
    for (const tab of ["insert", "slide", "view", "home"]) {
      await deck.tab(tab);
      for (const id of ["slides-prev", "slides-indicator", "slides-next", "slides-find-open"]) expect(deck.by("tool-tabs-end").find(`[data-testid='${id}']`).exists(), `${id} with ${tab}`).toBe(true);
    }
  });

  it("have only what looks at the slides on a deck that is locked, and no picture without a host's own", async () => {
    await open({ props: { readOnly: true } });
    expect(shown()).toEqual(["view: thumbs-toggle notes-toggle copy"]);
    deck.w.unmount();
    await open({ port: { PicturePicker: null } });
    expect(shown()[1]).toBe("insert: insert-table insert-chart add-textbox");
  });

  it("take what the host hides, moves and adds", async () => {
    const run = vi.fn();
    const toolbar = ref<ToolbarSetup>({ hide: ["strike"], move: { textBox: { tab: "home", before: "bold" } }, add: [{ tab: "end", control: { kind: "button", id: "share", icon: "mdi:plus", label: "Share" }, run }] });
    await open({ port: { toolbar } });
    expect(shown()[0]).toContain("sizeUp add-textbox bold italic underline fontColor");
    await deck.press("fb-share");
    expect(run).toHaveBeenCalledOnce();
    toolbar.value = {};
    await nextTick();
    expect(shown()[0]).toContain("underline strike");
  });
});

it("one [?] has the text of the open tab and that of the editor", async () => {
  await open();
  const tips = () => deck.by("slides-toolbar").findAll("[data-help]").map((x) => x.attributes("data-help")!);
  expect(tips()).toHaveLength(1);
  expect(tips()[0]).toBe("slides_fmt_help\n\nslides_help\nslides_help_typing\nslides_help_placeholders");
  await deck.press("tool-tab-view");
  expect(tips()).toEqual(["slides_help\nslides_help_typing\nslides_help_placeholders"]);
});

describe("the text format in Home", () => {
  const FORMATS = ["fb-font", "fb-size", "fb-bold", "fb-fontColor", "fb-align:center", "fb-bullets", "fb-indentMore"];

  it("is always there: grey and empty without text being typed, lit while there is", async () => {
    await open();
    expect(FORMATS.map(deck.off)).toEqual(FORMATS.map(() => true));
    expect((deck.by("fb-size").element as HTMLInputElement).value).toBe("");
    const before = shown()[0];
    await deck.edit(...TITLE);
    await vi.waitFor(() => expect((deck.by("fb-size").element as HTMLInputElement).value).toBe("24"));
    expect(FORMATS.map(deck.off)).toEqual(FORMATS.map(() => false));
    expect(shown()[0]).toBe(before);
    expect(deck.w.find(".sdv-stage [data-testid^='fb-'], [data-testid='slide-format-bar']").exists()).toBe(false);
    await deck.input().trigger("keydown", { key: "Escape" });
    await deck.settle();
    expect(FORMATS.map(deck.off)).toEqual(FORMATS.map(() => true));
  });

  it("a press on it formats the text and typing goes on, also from the size box and beside the buttons", async () => {
    await open();
    await deck.edit(...TITLE);
    await deck.press("fb-bold");
    expect(deck.calls).toEqual([["formatText", 1, 2, 0, 0, 3, { bold: true }, null]]);
    expect(typingIn()).toBe(true);
    const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    deck.by("tool-bar-home").element.dispatchEvent(down);
    expect(down.defaultPrevented).toBe(true);
    const size = deck.by("fb-size").element as HTMLInputElement;
    size.focus();
    await deck.settle();
    expect(deck.input().exists()).toBe(true);
    await deck.by("fb-size").setValue("40");
    await deck.settle();
    expect(deck.calls[1]).toEqual(["formatText", 1, 2, 0, 0, 3, { size: 4000 }, null]);
    expect(typingIn()).toBe(true);
    await deck.press("tool-tab-view");
    expect(typingIn()).toBe(true);
  });
});

describe("undo and redo", () => {
  const lit = () => ["fb-undo", "fb-redo"].map((id) => !deck.off(id));

  it("are lit only with something to undo or redo, a text that is not written yet too", async () => {
    await open();
    expect(lit()).toEqual([false, false]);
    await deck.edit(...TITLE);
    expect(lit()).toEqual([false, false]);
    await deck.input().setValue("One more");
    expect(lit()).toEqual([true, false]);
    await deck.press("fb-undo");
    expect([deck.input().element.value, deck.calls, lit()]).toEqual(["One", [], [false, false]]);
    await deck.edit(...TITLE);
    await deck.press("fb-bold");
    expect(lit()).toEqual([true, false]);
    await deck.press("fb-undo");
    expect(deck.calls[1][0]).toBe("revert");
    expect(lit()).toEqual([false, true]);
    await deck.press("fb-redo");
    expect([deck.calls[2][0], lit()]).toEqual(["formatText", [true, false]]);
  });

  it("show the slide of the step, unless another one is gone to meanwhile", async () => {
    let version = 1;
    let written = () => {};
    const revert = () => new Promise((done) => (written = () => done({ fileVersion: `${++version}0:100`, revisionId: null })));
    await open({ host: { revert } });
    const at = () => (deck.w.findComponent(SlideEditor).vm as unknown as { current: number }).current;
    for (let i = 0; i < 2; i++) {
      await deck.edit(...TITLE);
      await deck.press("fb-bold");
    }
    await deck.press("slides-next");
    await deck.press("fb-undo");
    written();
    await deck.settle();
    expect(at()).toBe(0);
    await deck.press("fb-undo");
    await deck.press("slides-next");
    await deck.press("slides-next");
    written();
    await deck.settle();
    expect(at()).toBe(2);
  });

  it("take back an arrow key's move that is not written yet, as the key does", async () => {
    await open();
    await deck.pick(...PICTURE);
    await deck.by("slide-deck-viewer").trigger("keydown", { key: "ArrowRight" });
    expect(lit()).toEqual([true, false]);
    await deck.press("fb-undo");
    expect([deck.calls, lit()]).toEqual([[], [false, false]]);
  });
});

describe("inserts and slides", () => {
  it("call what the menus call", async () => {
    await open();
    await deck.press("slides-insert-table");
    await deck.press("slides-insert-table-3x4");
    await deck.press("slides-insert-chart");
    await deck.press("slides-insert-chart-pie");
    await deck.press("fb-slideAdd");
    await deck.press("fb-slideLayout");
    await deck.press("fb-slideLayout-slide-layout-2");
    expect(deck.calls.map((c) => [c[0], ...c.slice(1, 4)])).toEqual([
      ["insertTable", 1, 3, 4],
      ["insertChart", 1, "pie", expect.anything()],
      ["editSlides", [{ kind: "add", after: 1 }]],
      ["changeLayout", 1, 2],
    ]);
    await deck.press("slides-insert-picture");
    expect(deck.by("picker").exists()).toBe(true);
    await deck.press("slides-add-textbox");
    expect(typingIn()).toBe(true);
  });

  it("write the text being typed first", async () => {
    await open();
    await deck.edit(...TITLE);
    await deck.input().setValue("Uno");
    await deck.press("slides-insert-chart");
    await deck.press("slides-insert-chart-bar");
    await vi.waitFor(() => expect(deck.calls.map((c) => c[0])).toEqual(["editText", "insertChart"]));
  });

  it("move, delete and duplicate only where it can be done", async () => {
    await open();
    const off = () => ["fb-slideDuplicate", "fb-slideDelete", "fb-slideUp", "fb-slideDown", "slides-prev", "slides-next"].map(deck.off);
    expect(off()).toEqual([false, false, true, false, true, false]);
    await deck.press("slides-next");
    await deck.press("slides-next");
    expect(off()).toEqual([false, false, false, true, false, true]);
    await deck.press("fb-slideUp");
    expect(deck.calls[0]).toEqual(["editSlides", [{ kind: "move", slide: 3, to: 2 }]]);
  });
});

describe("the tabs of the selection", () => {
  const tabs = () => deck.w.findAll("[role='tab']").map((x) => x.attributes("data-testid")!.slice(9));
  const openTab = () => deck.w.find("[role='tab'][aria-selected='true']").attributes("data-testid")!.slice(9);

  it("Shape comes with a shape, does not open itself or take the focus, and has what the shape can do", async () => {
    await open();
    expect(tabs()).toEqual(["home", "insert", "slide", "view"]);
    await deck.pick(...PICTURE);
    expect([tabs(), openTab(), document.activeElement]).toEqual([["home", "insert", "slide", "view", "shape"], "home", deck.by("slide-deck-viewer").element]);
    expect(shown()[4]).toBe("shape: arrange:front arrange:forward arrange:backward arrange:back shapeDuplicate shapeDelete replacePicture");
    await deck.press("fb-arrange:back");
    await deck.press("fb-shapeDuplicate");
    await deck.press("fb-shapeDelete");
    expect(deck.calls.map((c) => c.slice(0, 4))).toEqual([["reorderShape", 1, 90, "back"], ["duplicateShape", 1, 90], ["deleteShape", 1, 90]]);
    await deck.pick(200, 400);
    expect(shown()[4]).toMatch(/shapeDelete chartData$/);
    await deck.pick(930, 530);
    expect(tabs()).toEqual(["home", "insert", "slide", "view"]);
  });

  it("Table works on the cell pressed, or typed in, and stays on it", async () => {
    await open({ table: true, slides: [{ title: "One" }] });
    // The second row, first column.
    await deck.pick(240, 345);
    expect(tabs()).toEqual(["home", "insert", "slide", "view", "shape", "table"]);
    await deck.press("fb-table:row_above");
    await deck.press("fb-table:col_right");
    expect(deck.calls).toEqual([["editTable", 1, 92, "row_above", 1, 0], ["editTable", 1, 92, "col_right", 2, 0]]);
    expect(tabs()).toContain("table");
    await deck.edit(110, 312);
    expect(typingIn()).toBe(true);
    await deck.press("fb-table:col_left");
    expect(deck.calls[2]).toEqual(["editTable", 1, 92, "col_left", 0, 0]);
    // Typing goes on in the same cell, which is one further right now.
    expect(typingIn()).toBe(true);
    expect(deck.input().element.value).toBe("r0c1");
  });

  it("Table does not come for a table reached by keys, as its menu has no table commands then; a press on a cell brings it", async () => {
    await open({ table: true, slides: [{ title: "One" }] });
    await deck.pick(300, 70);
    await deck.by("slide-deck-viewer").trigger("keydown", { key: "Tab" });
    await nextTick();
    expect(tabs()).toEqual(["home", "insert", "slide", "view", "shape"]);
    await deck.pick(240, 345);
    expect([tabs().includes("table"), deck.off("fb-table:row_above")]).toEqual([true, false]);
  });
});

it("a .ppt cannot take inserts and copies: they are grey, and the [?] says why", async () => {
  await open({ port: { file: { key: () => "a.ppt", has: () => true, name: () => "a.ppt", version: () => undefined } } });
  expect(["slides-insert-picture", "slides-insert-table", "slides-insert-chart", "slides-add-textbox", "fb-slideDuplicate", "fb-slideAdd"].map(deck.off)).toEqual([true, true, true, true, true, false]);
  expect(deck.by("slides-legacy-banner").exists()).toBe(true);
});

it("folds what does not fit in a tab, the least used first, at every width", async () => {
  await open();
  await deck.pick(...PICTURE);
  for (const [tab, never] of [["home", ["fb-undo", "fb-redo", "fb-bold", "fb-italic", "fb-underline"]], ["insert", []], ["slide", []], ["view", []], ["shape", []]] as const) {
    const bar = deck.by(`tool-bar-${tab}`);
    const ids = (sel: string) => bar.findAll(`${sel} button[data-testid], ${sel} input[data-testid]`).map((c) => c.attributes("data-testid")!);
    const all = ids(".fb-items");
    for (const width of [1400, 1000, 755, 520, 420, 200]) {
      deck.seen.get(bar.element)!([{ contentRect: { width } }]);
      await nextTick();
      const inline = ids(".fb-items");
      expect(inline, `${tab} at ${width} px`).toEqual(expect.arrayContaining([...never]));
      if (inline.length === all.length) continue;
      await bar.find("[data-testid='fb-more']").trigger("click");
      expect([...inline, ...ids(".fb-more-pop")].sort(), `${tab} at ${width} px`).toEqual([...all].sort());
      await bar.find("[data-testid='fb-more']").trigger("click");
    }
  }
});
