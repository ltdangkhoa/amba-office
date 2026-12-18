// The cell editor covers the cell, widens over the next columns like Excel (to the
// left when right-aligned, both ways when centred) up to the viewport edge — or stays at the
// cell's width when it wraps text — then wraps down to the bottom of the view and scrolls.
import { describe, expect, it } from "vitest";
import { CELL_PAD } from "../grid/cellFit.js";
import { editorRect, editorTextWidth, type EditorDom } from "./editorLayout.js";

const measure = { width: (_f: string, t: string) => [...t].length * 7 };
const box = { left: 200, top: 40, width: 80, height: 20 };
const base = { box, font: "14.67px Calibri", fontPx: 14.67, measure, minLeft: 40, maxRight: 600, maxBottom: 400 };
/** Line height of a 14.67 px font (LINE_HEIGHT 1.25). */
const LINE = Math.ceil(14.67 * 1.25);

describe("editorRect", () => {
  it("is exactly the cell while the text fits", () => {
    expect(editorRect({ ...base, text: "12", align: "left" })).toEqual({ ...box, wrapped: false, scrolls: false });
    expect(editorRect({ ...base, text: "", align: "right" })).toEqual({ ...box, wrapped: false, scrolls: false });
  });

  it("grows to the right for left-aligned text, up to the viewport edge, then wraps downward", () => {
    const r = editorRect({ ...base, text: "x".repeat(20), align: "left" });
    expect(r.left).toBe(200);
    expect(r.width).toBe(20 * 7 + 2 * CELL_PAD + 2);
    expect(r.wrapped).toBe(false);
    // One character more than the room left of the edge (400 px) wraps.
    const room = 600 - 200;
    const fits = Math.floor((room - 2 * CELL_PAD - 2) / 7);
    const edge = editorRect({ ...base, text: "x".repeat(fits), align: "left" });
    expect(edge.wrapped).toBe(false);
    const over = editorRect({ ...base, text: "x".repeat(fits + 1), align: "left" });
    expect(over.wrapped).toBe(true);
    expect(over.left + over.width).toBe(600);
    expect(over.height).toBe(2 * LINE + 2);
    const long = editorRect({ ...base, text: "chữ ".repeat(40), align: "left" });
    expect(long.left + long.width).toBe(600);
    expect(long.wrapped).toBe(true);
    expect(long.height).toBeGreaterThan(box.height);
  });

  it("a cell with wrap text keeps its width and grows downward", () => {
    const r = editorRect({ ...base, text: "Doanh thu thuần về bán hàng", align: "left", wrapText: true });
    expect(r.left).toBe(box.left);
    expect(r.width).toBe(box.width);
    expect(r.wrapped).toBe(true);
    expect(r.height).toBeGreaterThan(box.height);
    // Short text in a wrap cell stays one line, the cell's size.
    expect(editorRect({ ...base, text: "12", align: "left", wrapText: true })).toEqual({ ...box, wrapped: false, scrolls: false });
  });

  it("stops at the bottom of the view and scrolls inside past it", () => {
    const tall = editorRect({ ...base, text: Array(40).fill("dòng").join("\n"), align: "left" });
    expect(tall.top + tall.height).toBe(400);
    expect(tall.scrolls).toBe(true);
    const short = editorRect({ ...base, text: "a\nb", align: "left" });
    expect(short.scrolls).toBe(false);
    expect(short.height).toBe(2 * LINE + 2);
    // A cell already near the bottom never shrinks below itself.
    const low = editorRect({ ...base, box: { ...box, top: 395 }, text: "a\nb\nc", align: "left" });
    expect(low.height).toBe(box.height);
    expect(low.scrolls).toBe(true);
  });

  it("grows to the left for right-aligned text and both ways when centred", () => {
    const r = editorRect({ ...base, text: "x".repeat(20), align: "right" });
    expect(r.left + r.width).toBe(280);
    expect(r.left).toBeLessThan(200);
    const capped = editorRect({ ...base, text: "x".repeat(100), align: "right" });
    expect(capped.left).toBe(40);
    expect(capped.wrapped).toBe(true);
    const c = editorRect({ ...base, text: "x".repeat(20), align: "center" });
    expect(c.left).toBeLessThan(200);
    expect(c.left + c.width).toBeGreaterThan(280);
  });

  it("a line break makes it a multi-line editor", () => {
    const r = editorRect({ ...base, text: "a\nb\nc", align: "left" });
    expect(r.wrapped).toBe(true);
    expect(r.height).toBe(3 * LINE + 2);
    expect(r.width).toBe(box.width);
  });

  it("the text width of a line leaves the padding and the caret", () => {
    expect(editorTextWidth(80)).toBe(80 - 2 * CELL_PAD - 2);
    expect(editorTextWidth(4)).toBe(1);
  });

  // WebKit lays the text out wider than the measurer predicts; the textarea's own
  // scrollWidth / scrollHeight decide, so the editor still reaches the edge and wraps.
  it("the textarea's own layout decides when the cap is reached and how tall the wrapped text is", () => {
    const calls: number[] = [];
    const dom = (text: string, perChar: number, lineH = 19): EditorDom => ({
      naturalWidth: () => text.length * perChar + 6,
      wrappedHeight: (width) => {
        calls.push(width);
        return Math.ceil((text.length * perChar) / (width - 6)) * lineH + 1;
      },
    });
    // 50 characters: 358 px by the measurer (fits the 400 px room), 608 px in the webview.
    const text = "x".repeat(50);
    expect(editorRect({ ...base, text, align: "left" }).wrapped).toBe(false);
    const r = editorRect({ ...base, text, align: "left", dom: dom(text, 12) });
    expect(r.wrapped).toBe(true);
    expect(r.left + r.width).toBe(600);
    expect(calls).toEqual([400]); // measured at the capped width
    expect(r.height).toBe(2 * 19 + 1 + 1);
    expect(r.scrolls).toBe(false);
    // Taller than the room below the cell: stops at the bottom, scrolls inside.
    const long = "x".repeat(2000);
    const tall = editorRect({ ...base, text: long, align: "left", dom: dom(long, 12) });
    expect(tall.top + tall.height).toBe(400);
    expect(tall.scrolls).toBe(true);
    // A webview narrower than the measurer never makes the editor narrower than the measurer's need.
    const short = "x".repeat(20);
    expect(editorRect({ ...base, text: short, align: "left", dom: dom(short, 2) }).width).toBe(20 * 7 + 2 * CELL_PAD + 2);
  });

  it("wrap text with the DOM: the cell's width, the height from scrollHeight; unknown (0) falls back", () => {
    const text = "Doanh thu thuần về bán hàng";
    const dom: EditorDom = { naturalWidth: () => 300, wrappedHeight: (w) => (w === 80 ? 77 : 0) };
    const r = editorRect({ ...base, text, align: "left", wrapText: true, dom });
    expect([r.left, r.width, r.wrapped, r.height]).toEqual([box.left, box.width, true, 78]);
    const none: EditorDom = { naturalWidth: () => 0, wrappedHeight: () => 0 };
    expect(editorRect({ ...base, text, align: "left", wrapText: true, dom: none })).toEqual(editorRect({ ...base, text, align: "left", wrapText: true }));
  });
});
