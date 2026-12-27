/** Test kit: the mounted slide editor over a deck in memory. `calls` has every write; each makes a new version.
 * The spec brings the canvas (`getContext`) and the decoder. */
import { flushPromises, mount } from "@vue/test-utils";
import { vi } from "vitest";
import { defineComponent, h, ref } from "vue";
import { bareDocumentPort, noHistory } from "../document/port.testkit";
import { provideSlidePort, SlideEditor, type SlideHost, type SlidePort } from "./index";
import { CHAR_W, fakeDeck, type FakeSlide } from "./slides.testkit";
import type { PptxSlideLayout } from "./types";

const TABLE = { x: 100, y: 300, w: 300, h: 90 };
/** Adds table 92 to the first slide: 3 rows, 2 columns, each cell with its name. */
function withTable(l: PptxSlideLayout) {
  l.slides[0].shapes.push({ id: "92", name: "Table 11", kind: "shape", element: "table", rect: TABLE, frame: { ...TABLE }, rot: 0 });
  for (let i = 0; i < 6; i++) {
    const [r, c] = [Math.floor(i / 2), i % 2];
    const [x, y, text] = [TABLE.x + 150 * c + 5, TABLE.y + 30 * r, `r${r}c${c}`];
    l.texts.push({ slide: 0, shape: "92", editShape: "92", cell: [r, c], paragraph: 50 + i, shapePara: 0, start: 0, text, rect: { x, y, w: 4 * CHAR_W, h: 24 }, carets: [0, 1, 2, 3, 4].map((k): [number, number] => [k, x + k * CHAR_W]) });
  }
}

export interface OpenDeck {
  slides?: FakeSlide[];
  table?: boolean;
  port?: object;
  /** Calls of the host in place of ours. */
  host?: object;
  props?: object;
}

/** Opens it; `seen`: who asked for the width of what. */
export async function openDeck(o: OpenDeck = {}) {
  const seen = new Map<Element, (e: unknown[]) => void>();
  vi.stubGlobal("ResizeObserver", class {
    constructor(private cb: (e: unknown[]) => void) {}
    observe(el: Element) {
      seen.set(el, this.cb);
    }
    unobserve() {}
    disconnect() {}
  });
  const slides = o.slides ?? [{ title: "One", body: ["Growth"], picture: true, chart: true }, { title: "Two" }, { title: "Three" }];
  let version = 1;
  const calls: unknown[][] = [];
  const write = (name: string) => async (...a: unknown[]) => {
    calls.push([name, ...a.filter((x) => x !== undefined && !/^\d+:100$/.test(String(x)))]);
    if (name === "editText") slides[Number(a[0]) - 1].title = String(a[3]);
    return { fileVersion: `${++version}:100`, revisionId: `r${version}`, selected: [], ...(name === "duplicateShape" ? { shapeId: 90 } : {}) };
  };
  const names = ["editSlides", "revert", "editText", "createText", "formatText", "deleteShape", "duplicateShape", "replaceImage", "reorderShape", "pasteShapes", "changeLayout", "setNotes", "insertPicture", "insertTable", "insertChart", "setChartData", "transformShape", "editTable"];
  const readout = { bold: false, italic: false, underline: false, strike: false, size: 24, color: null, font: "Arial", align: "left", bullet: false, level: 0 };
  const host = {
    layout: async () => {
      const deck = fakeDeck(slides, `${version}:100`);
      if (o.table) withTable(deck.layout);
      return deck.layout;
    },
    slide: async () => new Uint8Array([0]),
    layouts: async () => ({ layouts: [{ number: 1, name: "Title" }, { number: 2, name: "Blank" }], slideLayouts: slides.map(() => 1) }),
    textFormat: async () => readout,
    chartData: async () => ({ editable: true, data: { categories: [], series: [] } }),
    tableGrid: async () => ({ cols: [150 * 12700, 150 * 12700], rows: [30 * 12700, 30 * 12700, 30 * 12700] }),
    ...Object.fromEntries(names.map((n) => [n, write(n)])),
    ...o.host,
  } as unknown as SlideHost;
  const port = { ...bareDocumentPort("a.pptx"), host: () => host, locale: () => "en", refusalText: () => null, drop: null, extras: () => ({ marks: ref([]), flashedSlides: ref([]), menuItems: () => [], history: noHistory }), ...o.port } as unknown as SlidePort;
  const w = mount(defineComponent({ setup: () => (provideSlidePort(port), () => h(SlideEditor, o.props as never)) }), { attachTo: document.body });
  const settle = async () => {
    for (let i = 0; i < 8; i++) {
      await flushPromises();
      await new Promise((r) => setTimeout(r, 0));
    }
  };
  await settle();
  const by = (id: string) => w.find(`[data-testid='${id}']`);
  const scale = () => (w.findComponent(SlideEditor).vm as unknown as { scale: number }).scale;
  const at = (x: number, y: number) => ({ clientX: x * scale(), clientY: y * scale(), button: 0 });
  /** A mouse press on a control, as a browser does it: the focus goes to it unless the press is taken. */
  const press = async (id: string) => {
    const el = by(id).element as HTMLButtonElement;
    const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    if (!el.disabled) el.dispatchEvent(down);
    if (!down.defaultPrevented) (document.activeElement as HTMLElement | null)?.blur();
    el.click();
    await settle();
  };
  return {
    w, seen, calls, by, press, settle,
    off: (id: string) => (by(id).element as HTMLButtonElement).disabled,
    tab: (id: string) => by(`tool-tab-${id}`).trigger("click"),
    input: () => w.find<HTMLTextAreaElement>("[data-testid='slide-typing-input']"),
    async pick(x: number, y: number) {
      by("slides-main").element.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true, cancelable: true, ...at(x, y) }));
      window.dispatchEvent(new MouseEvent("pointerup", at(x, y)));
      await settle();
    },
    async edit(x: number, y: number) {
      await by("slides-main").trigger("dblclick", at(x, y));
      await settle();
    },
  };
}
