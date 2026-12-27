// The text lines Rust sends with each page, held for exactly the layout shown.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope, ref } from "vue";
import type { DisplayList } from "amba-office-render";
import type { DocxLayoutUpdate, DocxPageLayout } from "./types";

const decoded = vi.hoisted(() => ({ lists: [] as DisplayList[] }));
vi.mock("amba-office-render", async (orig) => ({
  ...(await orig<typeof import("amba-office-render")>()),
  decodeDisplayList: (bytes: Uint8Array) => decoded.lists[bytes[0]],
}));

import { hit, isAsk, stepChar, stepLine, type LinkedPages, type TextPlace } from "./textLines";
import { pictures } from "./pictures";
import { useWordPages } from "./useWordPages";
import { countedAsWritten } from "./wordLines";
import { layoutName, pageWithLines } from "./wordLines.testkit";
import { fakeDocument, fakePlaced } from "./word.testkit";

const tick = () => new Promise((r) => setTimeout(r));
const settle = async () => {
  for (let i = 0; i < 6; i++) await tick();
};
let stop: () => void = () => {};
afterEach(() => {
  stop();
});

const doc = (texts: string[], version: string, generation: number, perPage = 2) => {
  const d = fakeDocument(texts.map((text, i) => ({ text, pageBreak: i > 0 && i % perPage === 0 })), version);
  return { ...d, layout: { ...d.layout, generation, seen: layoutName(generation, version) } };
};

function open(first: ReturnType<typeof doc>) {
  let now = first;
  decoded.lists = first.lists;
  let update: DocxLayoutUpdate | null = null;
  const version = ref(first.layout.fileVersion);
  const asked: [number, string][] = [];
  /** Pages asked for without their lines. */
  const bare: [number, string][] = [];
  /** The page as it is answered, for a host that is behind. */
  let answer = (page: number) => pageWithLines(now.layout, (n) => now.lists[n], page);
  let drawing = (page: number) => Uint8Array.from([page]);
  const host = {
    layout: vi.fn(async () => now.layout as DocxPageLayout),
    firstPages: vi.fn(async () => now.layout as DocxPageLayout),
    layoutUpdate: vi.fn(async () => update ?? Promise.reject(new Error("none"))),
    page: vi.fn(async (page: number, v: string, _markup?: boolean, lines?: boolean) => {
      if (!lines) {
        bare.push([page, v]);
        return drawing(page);
      }
      asked.push([page, v]);
      return answer(page);
    }),
  };
  const scope = effectScope();
  stop = () => scope.stop();
  const pages = scope.run(() =>
    useWordPages({
      port: { file: { key: () => "f", has: () => true, name: () => "f", version: () => version.value }, host: () => host, errorText: String, isStale: (e: unknown) => (e as { kind?: string })?.kind === "conflict", closing: { leaving: () => null, held: () => null }, live: undefined } as never,
      wanted: () => [0, 1],
    }),
  )!;
  return {
    pages,
    host,
    asked,
    bare,
    answers: (f: typeof answer) => void (answer = f),
    draws: (f: typeof drawing) => void (drawing = f),
    async change(to: ReturnType<typeof doc>, u: DocxLayoutUpdate | null) {
      [now, decoded.lists, update] = [to, to.lists, u];
      version.value = to.layout.fileVersion;
      await settle();
    },
  };
}
const delta = (from: [number, string], d: ReturnType<typeof doc>, changed: number[], relinked: number[]) =>
  ({ kind: "delta", baseVersion: layoutName(...from), same: [], changed, relinked, pages: changed.map((p) => d.layout.pages[p]), fragments: d.layout.fragments.filter((f) => changed.includes(f.page)), layout: { ...d.layout, pages: [], fragments: [] } }) as DocxLayoutUpdate;
const texts = (pages: LinkedPages, page: number) => pages(page)?.pieces.map((p) => p.lines.map((l) => [l.start, l.end]));

describe("Word page view: the text lines of the pages", () => {
  it("come with the pages, and say which layout they are of", async () => {
    const v = open(doc(["Một", "Hai ba", "Bốn"], "1", 5));
    await settle();
    expect(v.pages.seen()).toBe(layoutName(5, "1"));
    expect(texts(v.pages.linked!, 0)).toEqual([[[0, 3]], [[0, 6]]]);
    expect(v.pages.linked!(1)?.pieces[0].paragraph).toBe(2);
    expect(v.pages.lists.value.get(0)).toBe(decoded.lists[0]);
  });

  it("stay for pages an update leaves alone; changed and relinked ones are fetched again", async () => {
    const v = open(doc(["Một", "Hai", "Ba", "Bốn"], "1", 5));
    await settle();
    const old = v.pages.linked!(0);
    v.asked.length = 0;
    const next = doc(["Một", "Hai", "Ba", "Bốn năm"], "2", 6);
    await v.change(next, delta([5, "1"], next, [1], []));
    expect(v.asked).toEqual([[1, layoutName(6, "2")]]);
    expect(v.pages.linked!(0)).toBe(old);
    expect(v.pages.seen()).toBe(layoutName(6, "2"));
    expect(texts(v.pages.linked!, 1)).toEqual([[[0, 2]], [[0, 7]]]);
    v.asked.length = 0;
    const third = doc(["Một", "Hai", "Ba", "Bốn"], "3", 7);
    await v.change(third, delta([6, "2"], third, [1], [0]));
    expect(v.asked).toEqual([[0, layoutName(7, "3")], [1, layoutName(7, "3")]]);
  });

  it("a page answered after the update was asked for is fetched again: the update does not know of it", async () => {
    const first = doc(["Một", "Hai", "Ba", "Bốn"], "1", 5);
    const v = open(first);
    let late: (() => void) | undefined;
    v.answers((p) => pageWithLines(first.layout, (n) => first.lists[n], p));
    const page = v.host.page.getMockImplementation()!;
    // Page 1 is answered only once the update is on its way.
    v.host.page.mockImplementation(async (p: number, name: string, markup?: boolean, lines?: boolean) => {
      if (p === 1 && !late) await new Promise<void>((r) => (late = r));
      return page(p, name, markup, lines);
    });
    await settle();
    expect(v.pages.lists.value.has(1)).toBe(false);
    const next = doc(["Một dài", "Hai", "Ba", "Bốn"], "2", 6);
    v.host.layoutUpdate.mockImplementation(async () => {
      late!();
      await settle();
      expect(v.pages.lists.value.has(1)).toBe(true);
      v.answers((p) => pageWithLines(next.layout, (n) => next.lists[n], p));
      return delta([5, "1"], next, [0], []);
    });
    v.asked.length = 0;
    await v.change(next, null);
    await settle();
    await settle();
    expect(v.pages.seen()).toBe(layoutName(6, "2"));
    expect(v.asked.filter(([p]) => p === 1).pop()).toEqual([1, layoutName(6, "2")]);
  });

  it("a file whose first pages come but not the rest is not shown by a part", async () => {
    const first = doc(["Một", "Hai"], "1", 5);
    first.layout.partial = { estimate: 9 };
    const v = open(first);
    v.host.layoutUpdate.mockImplementation(() => Promise.reject("too long"));
    await settle();
    await settle();
    expect(v.host.firstPages).toHaveBeenCalledTimes(1);
    expect(v.host.layout).not.toHaveBeenCalled();
    expect([v.pages.layout.value, v.pages.error.value, v.pages.lists.value.size]).toEqual([null, "too long", 0]);
  });

  it("the rest of a file comes as a whole layout from a host that gives no update of its first pages", async () => {
    const first = doc(["Một", "Hai"], "1", 5);
    const whole = doc(["Một", "Hai", "Ba"], "1", 6);
    first.layout.partial = { estimate: 9 };
    const v = open(first);
    v.host.layout.mockImplementation(async () => {
      decoded.lists = whole.lists;
      v.answers((p) => pageWithLines(whole.layout, (n) => whole.lists[n], p));
      return whole.layout;
    });
    await settle();
    await settle();
    expect([v.pages.error.value, v.pages.layout.value?.partial, v.pages.layout.value?.paragraphCount]).toEqual([null, undefined, 3]);
  });

  it.each(["too_large", "document_too_large", "document_too_long", "read_timeout", "cancelled", "unreadable", "docx_corrupt"])("the rest of a file is not asked for twice when it is refused with %s", async (code) => {
    const first = doc(["Một", "Hai"], "1", 5);
    first.layout.partial = { estimate: 9 };
    const v = open(first);
    v.host.layoutUpdate.mockImplementation(() => Promise.reject({ kind: "invalid", code, message: "" }));
    await settle();
    await settle();
    expect(v.host.layout).not.toHaveBeenCalled();
    expect([v.pages.layout.value, v.pages.error.value]).toEqual([null, expect.anything()]);
  });

  describe("leaves no decoded picture behind", () => {
    let bitmaps = 0;
    const pictured = (d: ReturnType<typeof doc>) => (d.lists.forEach((l) => (l.images = [{ mime: "image/png", data: new Uint8Array(4) }] as never)), d);
    beforeEach(() => {
      bitmaps = 0;
      vi.stubGlobal("createImageBitmap", async () => (bitmaps++, { width: 10, height: 10, close: () => void bitmaps-- }));
    });
    afterEach(() => vi.unstubAllGlobals());

    it("when the rest of a file does not come", async () => {
      const first = pictured(doc(["Một", "Hai"], "1", 5));
      first.layout.partial = { estimate: 9 };
      const v = open(first);
      let refuse = () => {};
      v.host.layoutUpdate.mockImplementation(() => new Promise((_, no) => (refuse = () => no("too long"))));
      await settle();
      const list = v.pages.lists.value.get(0)!;
      await pictures.show(list);
      pictures.hide(list);
      expect(bitmaps).toBe(1);
      refuse();
      await settle();
      expect([v.pages.lists.value.size, bitmaps]).toEqual([0, 0]);
    });

    it("when the view goes while those of a new version are decoded", async () => {
      const v = open(doc(["Một"], "1", 5));
      await settle();
      let go = () => {};
      vi.stubGlobal("createImageBitmap", () => new Promise((yes) => (go = () => (bitmaps++, yes({ width: 10, height: 10, close: () => void bitmaps-- })))));
      const next = pictured(doc(["Hai"], "2", 6));
      await v.change(next, delta([5, "1"], next, [0], []));
      stop();
      go();
      await settle();
      expect(bitmaps).toBe(0);
    });
  });

  it("a page of another layout is not shown: a new layout is asked for", async () => {
    const [one, two] = [doc(["Một"], "1", 5), doc(["Một"], "1", 6)];
    const v = open(one);
    v.answers(() => pageWithLines(two.layout, (n) => two.lists[n], 0));
    v.host.layout.mockImplementation(async () => two.layout);
    await settle();
    expect(v.pages.seen()).toBe(layoutName(6, "1"));
    expect(v.pages.linked!(0)?.generation).toBe(6);
  });

  it("a page refused as not current: the update is asked for, and the page once more by its new name", async () => {
    const [one, two] = [doc(["Một"], "1", 5), doc(["Một"], "1", 6)];
    const v = open(one);
    v.answers(() => {
      throw { kind: "conflict", message: "", currentVersion: "1" };
    });
    v.host.layoutUpdate.mockImplementation(async () => {
      v.answers((p) => pageWithLines(two.layout, (n) => two.lists[n], p));
      return delta([5, "1"], two, [0], []);
    });
    await settle();
    expect(v.host.layoutUpdate).toHaveBeenCalledTimes(1);
    expect(v.asked).toEqual([[0, layoutName(5, "1")], [0, layoutName(6, "1")]]);
    expect(v.pages.seen()).toBe(layoutName(6, "1"));
    expect(v.pages.linked!(0)?.generation).toBe(6);
    expect(v.pages.error.value).toBeNull();
  });

  it("pages refused again and again are not asked for in a loop, and no error is shown", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    const v = open(doc(["Một"], "1", 5));
    await settle();
    const shown = v.pages.lists.value.get(0);
    v.asked.length = 0;
    const next = doc(["Hai"], "2", 6);
    const refuse = () => {
      throw { kind: "conflict", message: "", currentVersion: "2" };
    };
    v.answers(refuse);
    v.draws(refuse);
    await v.change(next, delta([5, "1"], next, [0], []));
    await settle();
    expect(v.asked).toEqual([[0, layoutName(6, "2")], [0, layoutName(6, "2")]]);
    expect(v.bare).toEqual([[0, layoutName(6, "2")]]);
    expect(v.pages.error.value).toBeNull();
    // The pages before stay until there are others.
    expect(v.pages.lists.value.get(0)).toBe(shown);
    v.answers((p) => pageWithLines(next.layout, (n) => next.lists[n], p));
    await v.pages.reload();
    expect(v.pages.seen()).toBe(layoutName(6, "2"));
    warn.mockRestore();
  });

  describe("a page whose lines cannot be had is drawn without them", () => {
    let warn: ReturnType<typeof vi.spyOn>;
    beforeEach(() => void (warn = vi.spyOn(console, "warn").mockImplementation(() => {})));
    afterEach(() => warn.mockRestore());
    const refuse = () => {
      throw { kind: "conflict", message: "", currentVersion: "1" };
    };

    it.each([
      ["nothing but the drawing comes", (p: number) => Uint8Array.from([p])],
      ["they cannot be read", (p: number) => Uint8Array.from([...new TextEncoder().encode("AMBK"), 9, 9, 9, 9, p])],
      ["the host fails to give them", () => { throw new Error("no lines"); }],
    ])("%s", async (_, answer: (page: number) => Uint8Array) => {
      const first = doc(["Một", "Hai", "Ba"], "1", 5);
      const v = open(first);
      v.answers((p) => (p === 0 ? answer(p) : pageWithLines(first.layout, (n) => first.lists[n], p)));
      await settle();
      expect(v.pages.lists.value.get(0)).toBe(decoded.lists[0]);
      expect(v.pages.linked(0)).toBeNull();
      expect(v.pages.linked(1)?.page).toBe(1);
      expect(v.bare).toEqual([[0, layoutName(5, "1")]]);
      expect(warn).toHaveBeenCalledTimes(1);
    });

    it("refused, though the layout is still the current one", async () => {
      const first = doc(["Một"], "1", 5);
      const v = open(first);
      v.answers(refuse);
      v.host.layoutUpdate.mockImplementation(async () => ({ kind: "full", layout: first.layout }));
      await settle();
      await settle();
      expect(v.pages.lists.value.get(0)).toBe(decoded.lists[0]);
      expect(v.pages.linked(0)).toBeNull();
      expect([v.asked.length, v.bare.length]).toEqual([2, 1]);
    });

    it("refused in a new version of the file: that version is shown", async () => {
      const v = open(doc(["Một"], "1", 5));
      await settle();
      const next = doc(["Hai"], "2", 6);
      v.answers(refuse);
      await v.change(next, delta([5, "1"], next, [0], []));
      await settle();
      expect(v.pages.layout.value?.fileVersion).toBe("2");
      expect(v.pages.lists.value.get(0)).toBe(decoded.lists[0]);
      expect(v.pages.linked(0)).toBeNull();
    });

    it("the next layout gives it its lines, though the page did not change", async () => {
      const first = doc(["Một", "Hai", "Ba"], "1", 5);
      const v = open(first);
      v.answers((p) => (p === 0 ? Uint8Array.from([p]) : pageWithLines(first.layout, (n) => first.lists[n], p)));
      await settle();
      const next = doc(["Một", "Hai", "Bốn"], "2", 6);
      v.answers((p) => pageWithLines(next.layout, (n) => next.lists[n], p));
      await v.change(next, delta([5, "1"], next, [1], []));
      expect(v.pages.linked(0)?.page).toBe(0);
      expect(v.bare).toHaveLength(1);
    });
  });

  it("an update of another layout than the one held is not laid over it", async () => {
    const v = open(doc(["Một", "Hai", "Ba"], "1", 5));
    await settle();
    const next = doc(["Một", "Hai", "Bốn"], "2", 6);
    await v.change(next, delta([4, "0"], next, [1], []));
    expect(v.host.layout).toHaveBeenCalledTimes(1);
    expect(v.asked.slice(-2)).toEqual([[0, layoutName(6, "2")], [1, layoutName(6, "2")]]);
  });

  it("offsets of the layout count the characters of the file", () => {
    const { layout } = fakePlaced([{ x: 72, y: 72, w: 200, lines: ["TRANG 12 X"] }]);
    layout.fragments[0] = { ...layout.fragments[0], textRange: [0, 9], ownText: "Trang 1 X", objects: [{ at: 9, textAt: 8, x0: 0, x1: 1, top: 0, baseline: 1 }] };
    const l = countedAsWritten({ ...layout, breaks: [[0, 9]], textBreaks: [[0, 8]], revisions: [{ start: 9, end: 10, textRange: [8, 9] } as never], comments: [{ start: [0, 9], end: [0, 10], textStart: [0, 8], textEnd: [0, 9] } as never] });
    expect(l.fragments[0]).toMatchObject({ start: 0, end: 9, text: "Trang 1 X", objects: [{ at: 8 }] });
    expect(l.breaks).toEqual([[0, 8]]);
    expect(l.revisions?.[0]).toMatchObject({ start: 8, end: 9 });
    expect(l.comments?.[0]).toMatchObject({ start: [0, 8], end: [0, 9] });
  });
});

describe("The test kit's lines", () => {
  const place = (a: unknown) => {
    const p = a as TextPlace;
    return isAsk(p) ? p : [p.piece, p.line, p.index, p.paragraph, p.offset, p.side];
  };
  it("the space at a wrap ends the upper line; one key passes the wrap; down goes into the cell below", async () => {
    const d = fakePlaced([
      { x: 72, y: 72, w: 200, lines: ["mot hai", "ba"] },
      { x: 72, y: 108, w: 100, lines: ["A"], cell: { x: 72, y: 108, w: 100, h: 18 } },
      { x: 172, y: 108, w: 100, lines: ["B"], cell: { x: 172, y: 108, w: 100, h: 18 } },
    ]);
    const { decodeLinkedPage } = await import("./textLines");
    const page = decodeLinkedPage(pageWithLines(d.layout, () => d.lists[0], 0)).linked;
    const pages: LinkedPages = (n) => (n ? null : page);
    const wrap = hit(pages, 0, 190, 80) as TextPlace;
    expect(place(wrap)).toEqual([0, 0, 8, 0, 8, "before"]);
    expect(place(stepChar(pages, wrap, "forward"))).toEqual([0, 1, 1, 0, 9, "after"]);
    const low = hit(pages, 0, 73, 98) as TextPlace;
    expect(place(stepLine(pages, low, "forward", 73))).toEqual([1, 0, 0, 1, 0, "after"]);
    expect(place(stepLine(pages, low, "forward", 200))).toEqual([2, 0, 1, 2, 1, "after"]);
  });
});
