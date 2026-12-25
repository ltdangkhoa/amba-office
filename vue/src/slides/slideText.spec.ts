import { describe, expect, it } from "vitest";
import { drawnChars, findInSlides, paragraphsOf, rangeRects, resolveSlideTarget, slidePlainText } from "./slideText";
import { fakeDeck, fakeReport, withLines, CHAR_W } from "./slides.testkit";
import type { PptxSlideLayout } from "./types";

describe("slide text", () => {
  const { layout } = fakeDeck(fakeReport(3));
  const paras = paragraphsOf(layout);

  it("rebuilds paragraphs and finds across slides ignoring case, with caret-exact rectangles", () => {
    expect(paras.map((p) => p.chars.join(""))).toContain("Doanh thu tăng 18%");
    const hits = findInSlides(paras, "doanh THU");
    expect(hits.map((h) => h.slide)).toEqual([0, 1, 2]);
    const r = findInSlides(paras, "tăng")[0].rects[0];
    expect(r).toEqual({ x: 80 + 10 * CHAR_W, y: 140, w: 4 * CHAR_W, h: 30 });
    expect(findInSlides(paras, "  ")).toEqual([]);
  });

  it("joins the lines of a wrapped paragraph and splits a match over them", () => {
    const l: PptxSlideLayout = withLines({
      ...layout,
      texts: [
        { slide: 0, shape: "3", paragraph: 0, start: 0, text: "Doanh thu ", rect: { x: 10, y: 10, w: 100, h: 20 }, carets: Array.from({ length: 11 }, (_, i): [number, number] => [i, 10 + i * 10]) },
        { slide: 0, shape: "3", paragraph: 0, start: 10, text: "thuần", rect: { x: 10, y: 30, w: 50, h: 20 }, carets: Array.from({ length: 6 }, (_, i): [number, number] => [10 + i, 10 + i * 10]) },
      ],
    });
    const p = paragraphsOf(l);
    expect(p).toHaveLength(1);
    const hit = findInSlides(p, "thu thuần")[0];
    expect(hit.rects).toEqual([
      { x: 70, y: 10, w: 40, h: 20 },
      { x: 10, y: 30, w: 50, h: 20 },
    ]);
    expect(rangeRects(p[0], 0, 5)[0].x).toBe(10);
  });

  it("resolves #s2 and quote targets and copies a slide's text", () => {
    expect(resolveSlideTarget(layout, paras, { kind: "slide", slide: 2 })).toEqual({ slide: 1, hit: null });
    expect(resolveSlideTarget(layout, paras, { kind: "slide", slide: 9 })).toBeNull();
    const q = resolveSlideTarget(layout, paras, { kind: "quote", quote: "biên lợi nhuận" });
    expect(q && q !== "unsupported" && q.slide).toBe(0);
    expect(resolveSlideTarget(layout, paras, { kind: "cell", range: "A1" })).toBe("unsupported");
    expect(slidePlainText(paras, 0)).toBe("Kết quả kinh doanh quý III\nDoanh thu tăng 18%\nBiên lợi nhuận 14%");
  });

  it("draws typed text in the capitals of the letters beside it", () => {
    const { layout } = fakeDeck([{ title: "T", body: ["Báo cáo 2026 quý"] }]);
    const look = { font: "", size: 24, shift: 0, color: "", underline: false, strike: false };
    layout.texts[1].runs = [{ ...look, start: 0, end: 7, capitals: true }, { ...look, start: 7, end: 16 }];
    const p = paragraphsOf(layout)[1];
    expect(p.chars.join("")).toBe("Báo cáo 2026 quý");
    const drawn = (text: string) => drawnChars(p, text).join("");
    expect(drawn("Báo cáo 2026 quý")).toBe("BÁO CÁO 2026 quý");
    expect(drawn("Báo cáoß 2026 quý")).toBe("BÁO CÁOSS 2026 quý");
    expect(drawnChars(p, "Báo cáoß")).toHaveLength(8);
    expect(drawn("Báo cáo 2026 quý ba")).toBe("BÁO CÁO 2026 quý ba");
    expect(drawn("xa Báo cáo 2026 quý")).toBe("XA BÁO CÁO 2026 quý");
    expect(drawnChars(null, "ab")).toEqual(["a", "b"]);
  });

  it("keeps the blanks of a line that has nothing else, and the break at the end", () => {
    const { layout } = fakeDeck([{ title: "T", body: ["A"] }]);
    const a = layout.texts[1];
    layout.texts = [a, { ...a, start: 2, text: "  " }, { ...a, start: 5, text: "B" }, { ...a, start: 7, text: "" }];
    expect(paragraphsOf(layout)[0].chars.join("")).toBe("A\u000b  \u000bB\u000b");
  });

  it("reads a line break as U+000B so that saving the paragraph keeps it, and finds across it", () => {
    const line = (start: number, text: string, y: number) => ({ slide: 0, shape: "3", paragraph: 0, start, text, rect: { x: 10, y, w: text.length * 10, h: 20 }, carets: [...text, ""].map((_, i): [number, number] => [start + i, 10 + i * 10]) });
    const p = paragraphsOf(withLines({ ...layout, texts: [line(0, "Địa chỉ:", 10), line(9, "12 Huệ", 30)] }));
    expect(p[0].chars.join("")).toBe("Địa chỉ:\u000b12 Huệ");
    expect(findInSlides(p, "chỉ: 12").map((h) => h.rects)).toEqual([[{ x: 50, y: 10, w: 40, h: 20 }, { x: 10, y: 30, w: 20, h: 20 }]]);
    // Turned text has no lines to look in: a line of it is taken whole.
    const turned = paragraphsOf({ ...layout, lines: undefined, texts: [{ ...line(0, "Địa chỉ:", 10), carets: [] }] });
    expect(findInSlides(turned, "chỉ")[0].rects).toEqual([{ x: 10, y: 10, w: 80, h: 20 }]);
    expect(slidePlainText(p, 0)).toBe("Địa chỉ: 12 Huệ");
  });
});
