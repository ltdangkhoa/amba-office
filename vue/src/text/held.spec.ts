// The pages of one layout over its updates, and places found again on them.
import { describe, expect, it } from "vitest";
import { heldPages, type LaidOut } from "./held";
import { decodeLinkedPage } from "./links";
import { document, LEFT, LINE, mid, pageBytes, rect, short, TOP, type PieceSpec } from "./lines.testkit";
import { hit, type TextPlace } from "./lines";
import { placeOf, type TextPart } from "./place";
import { stepChar } from "./follow";

/** No version: nothing may take one for the other. */
const name = (generation: number, fileVersion: string) => `layout ${generation} of ${fileVersion}`;
const layout = (generation: number, fileVersion: string, pageCount = 3): LaidOut => ({ generation, fileVersion, seen: name(generation, fileVersion), pageCount });
const page = (generation: number, fileVersion: string, n: number, text = "abc") => decodeLinkedPage(pageBytes({ generation, fileVersion, page: n }, [{ paragraph: n, lines: [{ text }] }])).linked;
const delta = ([generation, version]: [number, string], to: LaidOut, changed: number[] = [], relinked: number[] = []) => ({ kind: "delta" as const, baseVersion: name(generation, version), changed, relinked, layout: to });

describe("heldPages", () => {
  const open = () => {
    const h = heldPages();
    expect([h.seen, h.pageCount, h.add(page(7, "v1", 0)), h.update(delta([7, "v1"], layout(7, "v2")))]).toEqual([null, 0, false, false]);
    expect(h.update({ kind: "full", layout: layout(7, "v1") })).toBe(true);
    for (const n of [0, 1, 2]) expect(h.add(page(7, "v1", n))).toBe(true);
    return h;
  };
  const loaded = (h: ReturnType<typeof open>) => [0, 1, 2, 3].filter((n) => h.pages(n));

  it("takes only pages of the layout it holds", () => {
    const h = open();
    h.drop(1);
    expect([h.add(page(8, "v1", 1)), h.add(page(7, "v0", 1)), h.add(page(7, "v1", 3)), loaded(h)]).toEqual([false, false, false, [0, 2]]);
    expect([h.add(page(7, "v1", 1)), loaded(h)]).toEqual([true, [0, 1, 2]]);
  });

  it("does not answer from a page that changed, or whose links did, until it is there again", () => {
    const h = open();
    expect(h.update(delta([7, "v1"], layout(7, "v2"), [1], [2]))).toBe(true);
    expect([loaded(h), h.seen]).toEqual([[0], name(7, "v2")]);
    expect(hit(h.pages, 1, LEFT, mid(0))).toEqual({ ask: "page", page: 1 });
    // One that was on its way when the update came is of the layout before.
    expect([h.add(page(7, "v1", 1)), h.add(page(7, "v2", 1, "new")), loaded(h)]).toEqual([false, true, [0, 1]]);
    expect(short(hit(h.pages, 1, 500, mid(0)))).toEqual([1, 1, 3]);
    // The page that did not change goes on, whatever its block says, also over a second update and another generation.
    expect([h.update(delta([7, "v2"], layout(9, "v2"))), loaded(h), h.pages(0)!.fileVersion]).toEqual([true, [0, 1], "v1"]);
  });

  it("changes nothing for an update of another version, and holds nothing of the old layout after a whole one", () => {
    const h = open();
    const { seen } = h;
    expect([h.update(delta([7, "v5"], layout(7, "v6"), [0, 1, 2])), h.seen, loaded(h)]).toEqual([false, seen, [0, 1, 2]]);
    expect([h.update({ kind: "full", layout: layout(8, "v1") }), loaded(h), h.add(page(7, "v1", 0))]).toEqual([true, [], false]);
    // What an edit took along stays that of its place.
    expect([seen, h.seen]).toEqual([name(7, "v1"), name(8, "v1")]);
  });

  it("has no page past the end of a shorter document", () => {
    const h = open();
    h.update(delta([7, "v1"], layout(7, "v2", 1)));
    expect([loaded(h), h.pageCount]).toEqual([[0], 1]);
    h.update(delta([7, "v2"], layout(7, "v3", 3), [1, 2]));
    expect(loaded(h)).toEqual([0]);
  });
});

describe("placeOf", () => {
  const WRAPPED: PieceSpec[] = [
    { paragraph: 0, lines: [{ text: "Mở đầu" }] },
    { paragraph: 1, rect: rect(LEFT, TOP + LINE, 468, 2 * LINE), lines: [{ text: "Doanh thu " }, { text: "tăng mạnh" }] },
  ];
  type Side = TextPlace["side"];
  const at = (pages: ReturnType<typeof document>, paragraph: number, offset: number, side: Side = "after", near = 0, parts?: TextPart[]) => placeOf(pages, pages.held.length, { paragraph, offset, side, page: near }, parts);
  const where = (a: ReturnType<typeof at>) => a && ("ask" in a ? a : [a.page, a.piece, a.line, a.index, a.side]);

  it("finds each offset, both sides of a wrap, and the end when the text is shorter", () => {
    const pages = document(WRAPPED);
    expect([at(pages, 1, 12), at(pages, 1, 19), at(pages, 1, 99)].map(where)).toEqual([[0, 1, 1, 2, "after"], [0, 1, 1, 9, "after"], [0, 1, 1, 9, "after"]]);
    expect([at(pages, 1, 10), at(pages, 1, 10, "before")].map(where)).toEqual([[0, 1, 1, 0, "after"], [0, 1, 0, 10, "before"]]);
    // Elsewhere, and where the wrap is no more, the side makes no difference.
    expect(at(pages, 1, 4, "before")).toEqual(at(pages, 1, 4));
    expect(where(at(document([{ paragraph: 1, lines: [{ text: "Doanh thu tăng" }] }]), 1, 10, "before"))).toEqual([0, 0, 0, 10, "after"]);
    expect([at(pages, 7, 0), at(document([]), 0, 0), at(document(), 0, 0)]).toEqual([null, null, null]);
  });

  it("asks for the page a paragraph goes on to, or comes from", () => {
    const first: PieceSpec[] = [{ paragraph: 0, lines: [{ text: "ab ", ending: "wrap", next: [1, 0, 0], joinsNext: true }] }];
    const second: PieceSpec[] = [{ paragraph: 0, lines: [{ text: "cd", start: 3, previous: [0, 0, 0], joinsPrevious: true }] }];
    const [one, two, both] = [document(first, null), document(null, second), document(first, second)];
    const ask = (page: number) => ({ ask: "page", page });
    expect([at(one, 0, 2), at(one, 0, 3, "before"), at(one, 0, 3), at(one, 0, 5)].map(where)).toEqual([[0, 0, 0, 2, "after"], [0, 0, 0, 3, "before"], ask(1), ask(1)]);
    expect([at(two, 0, 4), at(two, 0, 3), at(two, 0, 3, "before"), at(two, 0, 1)].map(where)).toEqual([[1, 0, 0, 1, "after"], [1, 0, 0, 0, "after"], ask(0), ask(0)]);
    expect([at(both, 0, 3), at(both, 0, 3, "before"), at(both, 0, 5)].map(where)).toEqual([[1, 0, 0, 0, "after"], [0, 0, 0, 3, "before"], [1, 0, 0, 2, "after"]]);
  });

  it("takes the page from the layout when no loaded page has the paragraph", () => {
    const pages = document(WRAPPED, null, null, null);
    const parts = [{ page: 1, start: 0 }, { page: 2, start: 40 }];
    expect([at(pages, 5, 3, "after", 0, parts), at(pages, 5, 40, "after", 0, parts), at(pages, 5, 70, "after", 0, parts)]).toEqual([1, 2, 2].map((page) => ({ ask: "page", page })));
    // Without it: the page the caret was on, if that is not loaded; else nothing is known.
    expect([at(pages, 5, 3, "after", 3), at(pages, 5, 3), at(pages, 5, 3, "after", 9)]).toEqual([{ ask: "page", page: 3 }, null, null]);
    // The layout names a page that is there and does not have it.
    expect(at(pages, 5, 3, "after", 0, [{ page: 0, start: 0 }])).toBeNull();
  });

  it("stays on its page in a header, and leaves a header row that is drawn again", () => {
    const head: PieceSpec = { paragraph: 100, kind: 1, lines: [{ text: "Hhead" }] };
    const row = (repeated: boolean): PieceSpec => ({ paragraph: 1, repeated, lines: [{ text: "đầu" }] });
    const pages = document([head, row(false)], [head, row(true)], [head, row(true)]);
    expect([0, 1, 2, 9].map((near) => where(at(pages, 100, 2, "after", near)))).toEqual([0, 1, 2, 2].map((page) => [page, 0, 0, 2, "after"]));
    expect(where(at(pages, 1, 2, "after", 2))).toEqual([0, 1, 0, 2, "after"]);
    // The same header on another page is not the one that is edited.
    expect(at(document([head], null), 100, 2, "after", 1)).toEqual({ ask: "page", page: 1 });
    expect(where(at(document([head], []), 100, 2, "after", 1))).toEqual([0, 0, 0, 2, "after"]);
  });

  it("asks for the page of a header row when only those that draw it again are loaded", () => {
    const row = (repeated: boolean): PieceSpec => ({ paragraph: 1, repeated, lines: [{ text: "đầu" }] });
    const ask = (page: number) => ({ ask: "page", page });
    expect(at(document(null, [row(true)]), 1, 2, "after", 1)).toEqual(ask(0));
    // One page after the other, or at once where the layout tells it.
    expect(at(document(null, null, [row(true)]), 1, 2, "after", 2)).toEqual(ask(1));
    expect(at(document(null, [row(true)], [row(true)]), 1, 2, "after", 2)).toEqual(ask(0));
    expect(at(document(null, null, [row(true)]), 1, 2, "after", 2, [0, 1, 2].map((page) => ({ page, start: 0 })))).toEqual(ask(0));
    expect(where(at(document([row(false)], null, [row(true)]), 1, 2, "after", 2))).toEqual([0, 0, 0, 2, "after"]);
  });

  it("is before a character of several parts, inside right-to-left text, and asks in unknown text", () => {
    const joined = document([{ paragraph: 0, lines: [{ text: "ae\u0323\u0302b", places: [[0, 72], [1, 78], [4, 84], [5, 90]] }] }]);
    expect([1, 2, 3, 4].map((o) => (at(joined, 0, o) as TextPlace).offset)).toEqual([1, 1, 1, 4]);
    const turned = document([{ paragraph: 0, lines: [{ text: "שלום", gaps: true, places: [[0, 72], [4, 96]], runs: [[0, [1, 1, 1], [[6, 3, 3], [6, 2, 2], [6, 1, 1], [6, 0, 4]]]] }] }]);
    expect([0, 1, 2, 3, 4].map((o) => (at(turned, 0, o) as TextPlace).index)).toEqual([0, 1, 2, 3, 4]);
    const unknown = document([{ paragraph: 0, lines: [{ text: "axxxxb", places: [[0, 72], [1, 78], [5, 102], [6, 108]], unknown: [1] }] }]);
    expect([1, 3, 5].map((o) => at(unknown, 0, o)).map((a) => (a && "ask" in a ? a : (a as TextPlace).offset))).toEqual([1, { ask: "step" }, 5]);
  });

  it("goes over a page break and an empty line, as the arrow keys do", () => {
    const pages = document(
      [{ paragraph: 0, lines: [{ text: "ab\n", ending: "break" }, { text: "", ending: "pageBreak", next: [1, 0, 0] }] }],
      [{ paragraph: 0, lines: [{ text: "cd", start: 3, previous: [0, 0, 1] }] }],
    );
    expect([at(pages, 0, 3, "before"), at(pages, 0, 3), at(pages, 0, 2)].map(where)).toEqual([[0, 0, 1, 0, "before"], [1, 0, 0, 0, "after"], [0, 0, 0, 2, "after"]]);
    let p = at(pages, 0, 0) as TextPlace;
    for (let n = 0; n < 6; n++, p = stepChar(pages, p, "forward") as TextPlace) expect(at(pages, p.paragraph, p.offset, p.side, p.page)).toEqual(p);
  });
});
