import { describe, expect, it } from "vitest";
import type { PptxSlideLayout, SlideTextInfo } from "./types";
import { withLines } from "./slides.testkit";
import { caretAt, findOnSlide, findShape, rangeRects, rangeText, readingOrder, shapeAt, shapeKey, shapeText, slideText } from "./slideSelection";

const W = 10;
function line(shape: string, paragraph: number, text: string, x: number, y: number, start = 0): SlideTextInfo {
  const n = Array.from(text).length;
  return {
    slide: 0,
    shape,
    paragraph,
    start,
    text,
    rect: { x, y, w: n * W, h: 20 },
    carets: Array.from({ length: n + 1 }, (_, i): [number, number] => [start + i, x + i * W]),
  };
}

/** Drawing order: a right box, a table (2×2), a left box on the right box's row, a title on top,
 * a wrapped paragraph. */
function layout(): PptxSlideLayout {
  const texts = [
    line("5", 0, "Phải", 500, 100),
    line("7", 1, "Năm", 100, 300),
    line("7", 2, "2025", 300, 300),
    line("7", 3, "Doanh thu", 100, 330),
    line("7", 4, "120", 300, 330),
    line("4", 5, "Trái", 100, 101),
    line("2", 6, "Tiêu đề", 100, 20),
    line("9", 7, "một đoạn ", 100, 400),
    line("9", 7, "xuống dòng", 100, 420, 9),
  ];
  return withLines({
    fileVersion: "1:1",
    width: 960,
    height: 540,
    slideCount: 1,
    slides: [
      {
        title: "Tiêu đề",
        notes: "",
        hidden: false,
        shapes: [
          { id: "2", name: "Title 1", rect: { x: 90, y: 10, w: 700, h: 40 } },
          { id: "4", name: "Box", rect: { x: 90, y: 90, w: 200, h: 60 } },
          { id: "5", name: "Box", rect: { x: 490, y: 90, w: 200, h: 60 } },
          { id: "7", name: "Bảng 1", rect: { x: 90, y: 290, w: 400, h: 70 } },
          { id: "9", name: "", rect: { x: 90, y: 390, w: 400, h: 60 } },
        ],
      },
    ],
    texts,
    truncated: false,
  });
}

describe("slide text in reading order", () => {
  it("orders shapes top to bottom, then left to right, lines in drawing order", () => {
    const r = readingOrder(layout(), 0);
    expect(r.lines.map((l) => l.info.text)).toEqual(["Tiêu đề", "Trái", "Phải", "Năm", "2025", "Doanh thu", "120", "một đoạn ", "xuống dòng"]);
    expect(r.blocks.map((b) => b.shape)).toEqual(["2", "4", "5", "7", "9"]);
  });

  it("an empty paragraph above the text of a shape does not bring the shape forward", () => {
    const l = layout();
    // The right box begins with one; its text is below the left box's as before.
    l.texts = [line("5", 0, "", 500, 80), { ...line("5", 8, "Phải", 500, 110) }, ...l.texts.slice(1)];
    expect(readingOrder(l, 0).blocks.map((b) => b.shape)).toEqual(["2", "4", "5", "7", "9"]);
  });

  it("joins wrapped lines with a space, table cells with a tab, everything else with a line break", () => {
    const r = readingOrder(layout(), 0);
    expect(slideText(r)).toBe("Tiêu đề\nTrái\nPhải\nNăm\t2025\nDoanh thu\t120\nmột đoạn xuống dòng");
    expect(rangeText(r, { line: 0, index: 5 }, { line: 2, index: 2 })).toBe("đề\nTrái\nPh");
    expect(shapeText(r, "7")).toBe("Năm\t2025\nDoanh thu\t120");
  });

  it("carets: a press lands only on text or its shape; a drag takes the nearest line", () => {
    const r = readingOrder(layout(), 0);
    const shapes = layout().slides[0].shapes;
    expect(caretAt(r, 900, 500, true, shapes)).toBeNull();
    expect(caretAt(r, 121, 30, true, shapes)).toEqual({ line: 0, index: 2 });
    // Inside the table's shape but below its text: the table's last row, nearest cell.
    expect(caretAt(r, 301, 355, true, shapes)).toEqual({ line: 6, index: 0 });
    // Below every line: the last line, at its end.
    expect(caretAt(r, 900, 500, false)).toEqual({ line: 8, index: 10 });
    const rects = rangeRects(r, { line: 0, index: 2 }, { line: 1, index: 2 });
    expect(rects).toEqual([
      { x: 120, y: 20, w: 50, h: 20 },
      { x: 100, y: 101, w: 20, h: 20 },
    ]);
  });

  it("finds a quote across shapes, case and whitespace folded", () => {
    const r = readingOrder(layout(), 0);
    expect(findOnSlide(r, "TRÁI  phải")).toEqual([
      { line: 1, index: 0 },
      { line: 2, index: 4 },
    ]);
    expect(findOnSlide(r, "không có")).toBeNull();
  });

  it("names a shape by its name when unique, else by id; finds it by either", () => {
    const l = layout();
    const shapes = l.slides[0].shapes;
    expect(shapeKey(l, 0, shapes[0])).toBe("Title 1");
    expect(shapeKey(l, 0, shapes[1])).toBe("4");
    expect(shapeKey(l, 0, shapes[4])).toBe("9");
    expect(findShape(l, 0, "Bảng 1")?.id).toBe("7");
    expect(findShape(l, 0, "5")?.id).toBe("5");
    expect(findShape(l, 0, "Không có")).toBeNull();
    expect(shapeAt(l, 0, 500, 120)?.id).toBe("5");
    expect(shapeAt(l, 0, 900, 500)).toBeNull();
  });
});
