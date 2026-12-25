import { describe, expect, it } from "vitest";
import type { DisplayList } from "amba-office-render";
import type { DocxFragmentInfo } from "./types";
import { atCaretEdge, imageFileOf, MIN_PICTURE_PT, pictureAt, picturesOnPage, resizedBox, widthAtPointer } from "./wordImages";

const frag = (paragraph: number, y: number, h: number): DocxFragmentInfo => ({ paragraph, page: 0, rect: { x: 50, y, w: 400, h }, start: 0, end: 5, text: "Hello" });
const image = (x: number, y: number, w: number, h: number) => ({ kind: "image" as const, image: 0, dest: { x, y, w, h }, crop: null });
const list = (...items: ReturnType<typeof image>[]) => ({ items }) as unknown as DisplayList;

describe("picturesOnPage", () => {
  const obj = (at: number, x: number, w: number, top: number, h: number) => ({ at, x0: x, x1: x + w, top, baseline: top + h });
  const withObjects = (f: DocxFragmentInfo, ...objects: ReturnType<typeof obj>[]) => ({ ...f, objects });

  it("numbers the inline pictures of a paragraph in text order and ignores ones outside a paragraph", () => {
    const frags = [withObjects(frag(3, 100, 120), obj(2, 60, 40, 110, 40), obj(7, 200, 50, 110, 50)), withObjects(frag(4, 300, 60), obj(0, 60, 30, 310, 30))];
    const pics = picturesOnPage(list(image(200, 110, 50, 50), image(60, 110, 40, 40), image(60, 310, 30, 30), image(60, 700, 30, 30)), frags, 0);
    expect(pics.map((p) => [p.paragraph, p.index, p.rect.x])).toEqual([
      [3, 0, 60],
      [3, 1, 200],
      [4, 0, 60],
    ]);
  });

  it("leaves out a floating picture drawn over a paragraph's lines (BIN18)", () => {
    // A float at the left of the line that holds the paragraph's one inline picture.
    const frags = [withObjects(frag(3, 100, 120), obj(0, 210, 108, 130, 54))];
    const pics = picturesOnPage(list(image(56, 115, 144, 72), image(210, 130, 108, 54)), frags, 0);
    expect(pics.map((p) => [p.paragraph, p.index, p.rect.w])).toEqual([[3, 0, 108]]);
  });

  it("finds the topmost picture under a point", () => {
    const pics = picturesOnPage(list(image(60, 110, 40, 40), image(80, 120, 40, 40)), [withObjects(frag(1, 100, 100), obj(0, 60, 40, 110, 40), obj(1, 80, 40, 120, 40))], 0);
    expect(pictureAt(pics, 90, 130)?.index).toBe(1);
    expect(pictureAt(pics, 65, 112)?.index).toBe(0);
    expect(pictureAt(pics, 10, 10)).toBeNull();
  });
});

describe("resizing by a corner", () => {
  const rect = { x: 100, y: 200, w: 120, h: 60 };
  it("keeps the ratio and the opposite corner", () => {
    expect(resizedBox(rect, "se", 240)).toEqual({ x: 100, y: 200, w: 240, h: 120 });
    expect(resizedBox(rect, "nw", 60)).toEqual({ x: 160, y: 230, w: 60, h: 30 });
    expect(resizedBox(rect, "ne", 60)).toEqual({ x: 100, y: 230, w: 60, h: 30 });
    expect(resizedBox(rect, "sw", 60)).toEqual({ x: 160, y: 200, w: 60, h: 30 });
  });
  it("reads the width from the pointer and never goes below the minimum", () => {
    expect(widthAtPointer(rect, "se", 340)).toBe(240);
    expect(widthAtPointer(rect, "nw", 40)).toBe(180);
    expect(widthAtPointer(rect, "se", 101)).toBe(MIN_PICTURE_PT);
  });
});

describe("imageFileOf", () => {
  const file = (type: string) => new File([new Uint8Array([1])], "x", { type });
  it("takes the first image file of a paste", () => {
    const data = { files: [file("text/plain"), file("image/png")], items: [] } as unknown as DataTransfer;
    expect(imageFileOf(data)?.type).toBe("image/png");
    expect(imageFileOf({ files: [], items: [] } as unknown as DataTransfer)).toBeNull();
    expect(imageFileOf(null)).toBeNull();
  });
});

describe("atCaretEdge", () => {
  const pic = { page: 0, paragraph: 3, index: 0, rect: { x: 100, y: 110, w: 80, h: 40 } };
  const inline = { ...frag(3, 100, 60), objects: [{ at: 4, x0: 100, x1: 180, top: 110, baseline: 150 }] };

  it("gives the outer quarters of an inline picture to the caret and keeps the middle for selection", () => {
    expect(atCaretEdge(pic, [inline], 101)).toBe(true);
    expect(atCaretEdge(pic, [inline], 179)).toBe(true);
    expect(atCaretEdge(pic, [inline], 140)).toBe(false);
  });

  it("selects a picture that is no character of its paragraph (floating) wherever it is pressed", () => {
    expect(atCaretEdge(pic, [frag(3, 100, 60)], 101)).toBe(false);
  });
});
