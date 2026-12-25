// The cell editor element's view: its box over the cell (or merge) and the pane it shows in,
// its look, its style while it grows, wraps and scrolls out of view, the textarea's own
// measurements, and the scroll lock that keeps caret and IME keys from scrolling the grid.
import { describe, expect, it } from "vitest";
import type { CellRect, ViewState } from "../grid/geometry.js";
import { fontFor } from "../grid/textLayout.js";
import {
  createEditorScrollLock,
  EDITOR_KEY_DOWN_HOLD_MS,
  EDITOR_KEY_SCROLL_HOLD_MS,
  editorCellOf,
  editorDom,
  editorLayoutOf,
  editorLineHeight,
  editorLookOf,
  editorMeasurer,
  editorNaturalStyle,
  editorRectOf,
  editorStandbyStyle,
  editorWrappedStyle,
  holdsEditorScroll,
  isSecondaryPress,
  revealsEditorBeforeKey,
  type EditorCellStyle,
  type EditorMeasureStyle,
  type EditorViewGeometry,
} from "./editorView.js";

const COL = 80;
const ROW = 20;

/** A grid of 80 × 20 px cells after 40 px row headers and 20 px column headers. */
function grid(o: { frozenRows?: number; frozenCols?: number; merges?: CellRect[] } = {}): EditorViewGeometry {
  const frozenRows = o.frozenRows ?? 0;
  const frozenCols = o.frozenCols ?? 0;
  const cols = { offset: (i: number) => i * COL };
  const rows = { offset: (i: number) => i * ROW };
  return {
    rows,
    cols,
    headerW: 40,
    headerH: 20,
    frozenRows,
    frozenCols,
    frozenW: frozenCols * COL,
    frozenH: frozenRows * ROW,
    mergeAt: (r, c) => o.merges?.find((m) => r >= m.firstRow && r <= m.lastRow && c >= m.firstCol && c <= m.lastCol) ?? null,
    colX: (c, v) => 40 + cols.offset(c) - (c < frozenCols ? 0 : v.scrollLeft),
    rowY: (r, v) => 20 + rows.offset(r) - (r < frozenRows ? 0 : v.scrollTop),
  };
}

const view = (scrollLeft = 0, scrollTop = 0): ViewState => ({ width: 600, height: 300, scrollLeft, scrollTop });
const plain: EditorCellStyle = { fontName: "Calibri", fontSize: 11, bold: false, italic: false, hAlign: "general", wrap: false, fontColor: null, fill: null };
/** The measurer says 7 px a character. */
const measure = { width: (_f: string, t: string) => [...t].length * 7 };

/** The textarea as WebKit lays it out: 12 px a character, 19 px lines (as the host's DOM would answer). */
function webkit(text: string) {
  const perChar = 12;
  return (style: EditorMeasureStyle, read: "scrollWidth" | "scrollHeight") => {
    if (read === "scrollWidth") return text.length * perChar + 6;
    if (style.whiteSpace !== "pre-wrap") return 20;
    const room = parseFloat(style.width) - 6;
    return text.split("\n").reduce((n, l) => n + Math.max(1, Math.ceil((l.length * perChar) / room)), 0) * 19 + 1;
  };
}

const px = (v: string) => parseFloat(v);

function layoutAt(at: { row: number; col: number }, text: string, o: { style?: EditorCellStyle; v?: ViewState; dom?: boolean; geo?: EditorViewGeometry } = {}) {
  const cell = editorCellOf(o.geo ?? grid(), o.v ?? view(), at);
  const look = editorLookOf(o.style ?? plain);
  const rect = editorRectOf(cell, look, text, measure, o.dom ? editorDom(cell.box.height, webkit(text)) : undefined);
  return { cell, look, ...editorLayoutOf(cell, look, rect) };
}

describe("editorCellOf", () => {
  it("is the cell in view coordinates, unclipped, with the pane after the headers", () => {
    const c = editorCellOf(grid(), view(), { row: 1, col: 1 });
    expect(c.box).toEqual({ left: 40 + COL, top: 20 + ROW, width: COL, height: ROW });
    expect(c.pane).toEqual({ left: 40, top: 20 });
    expect([c.minLeft, c.maxRight, c.maxBottom]).toEqual([40, 600, 300]);
    // Scrolled: the box moves with the cell, even past the headers.
    expect(editorCellOf(grid(), view(100, 50), { row: 1, col: 1 }).box).toEqual({ left: 40 + COL - 100, top: 20 + ROW - 50, width: COL, height: ROW });
  });

  it("covers the whole merge from its first cell", () => {
    const geo = grid({ merges: [{ firstRow: 2, lastRow: 3, firstCol: 1, lastCol: 3 }] });
    expect(editorCellOf(geo, view(), { row: 3, col: 2 }).box).toEqual({ left: 40 + COL, top: 20 + 2 * ROW, width: 3 * COL, height: 2 * ROW });
  });

  it("a frozen cell's pane starts at the headers, a scrolling cell's after the frozen part", () => {
    const geo = grid({ frozenRows: 2, frozenCols: 1 });
    expect(editorCellOf(geo, view(30, 30), { row: 1, col: 0 })).toMatchObject({ box: { left: 40, top: 20 + ROW }, pane: { left: 40, top: 20 } });
    expect(editorCellOf(geo, view(30, 30), { row: 4, col: 3 })).toMatchObject({ box: { left: 40 + 3 * COL - 30, top: 20 + 4 * ROW - 30 }, pane: { left: 40 + COL, top: 20 + 2 * ROW } });
  });
});

describe("editorLookOf", () => {
  it("takes the cell's font, alignment, wrap and colours", () => {
    const s: EditorCellStyle = { ...plain, fontName: "Arial", fontSize: 14, bold: true, hAlign: "right", wrap: true, fontColor: 0xff0000ff, fill: 0x00ff0080 };
    const l = editorLookOf(s);
    expect(l).toMatchObject({ align: "right", font: fontFor(s), wrapText: true, color: "#FF0000", fill: "#00FF0080" });
    expect(l.px).toBe(parseFloat(/([\d.]+)px/.exec(fontFor(s))![1]));
    expect(editorLookOf({ ...plain, hAlign: "center" }).align).toBe("center");
    // Anything else (general, fill, justify …) edits left-aligned.
    for (const a of ["general", "left", "fill", "justify", "distributed"]) expect(editorLookOf({ ...plain, hAlign: a }).align).toBe("left");
  });

  it("without a style: Calibri 11, black on white, left, no wrap", () => {
    for (const s of [null, undefined]) {
      expect(editorLookOf(s)).toEqual({
        align: "left",
        font: fontFor({ fontName: "Calibri", fontSize: 11, bold: false, italic: false }),
        px: parseFloat(/([\d.]+)px/.exec(fontFor({ fontName: "Calibri", fontSize: 11, bold: false, italic: false }))![1]),
        wrapText: false,
        color: "#000",
        fill: "#fff",
      });
    }
  });

  it("the line height follows the font size", () => {
    expect(editorLineHeight(14.67)).toBe(Math.ceil(14.67 * 1.25));
    const l = layoutAt({ row: 0, col: 0 }, "1");
    expect(l.style.lineHeight).toBe(`${editorLineHeight(l.look.px)}px`);
    expect([l.style.font, l.style.color, l.style.background]).toEqual([l.look.font, "#000", "#fff"]);
  });
});

describe("editorLayoutOf", () => {
  it("opens exactly over the cell with its raw value", () => {
    const l = layoutAt({ row: 1, col: 1 }, "1200");
    expect([px(l.style.left), px(l.style.top), px(l.style.width), px(l.style.height)]).toEqual([l.cell.box.left, l.cell.box.top, l.cell.box.width, l.cell.box.height]);
    expect(l.style).toMatchObject({ whiteSpace: "pre", overflowWrap: "normal", overflowY: "hidden", clipPath: "none", pointerEvents: undefined, textAlign: "left" });
    expect([l.hidden, l.clipped]).toEqual([false, false]);
  });

  it("grows to the right over the next columns, to the left when right-aligned, then wraps", () => {
    const b = editorCellOf(grid(), view(), { row: 0, col: 0 }).box;
    const wide = layoutAt({ row: 0, col: 0 }, "x".repeat(30));
    expect(px(wide.style.left)).toBe(b.left);
    expect(px(wide.style.width)).toBeGreaterThan(b.width);
    const long = layoutAt({ row: 0, col: 0 }, "x".repeat(200));
    expect(px(long.style.left) + px(long.style.width)).toBe(600); // the viewport edge
    expect(px(long.style.height)).toBeGreaterThan(b.height);
    expect(long.style.whiteSpace).toBe("pre-wrap");
    expect(long.style.overflowWrap).toBe("anywhere");
    // A right-aligned cell grows to the left.
    const right = { ...plain, hAlign: "right" };
    const c = editorCellOf(grid(), view(), { row: 3, col: 2 }).box;
    const r = layoutAt({ row: 3, col: 2 }, "123456789012345", { style: right });
    expect(r.style.textAlign).toBe("right");
    expect(px(r.style.left) + px(r.style.width)).toBe(c.left + c.width);
    expect(px(r.style.left)).toBeLessThan(c.left);
  });

  it("a long text widens to the visible edge, then wraps and grows down from the textarea's own scrollHeight", () => {
    // 40 characters: 286 px by the measurer, 486 px in the webview: wider than the cell, no wrap yet.
    const b = editorCellOf(grid(), view(), { row: 0, col: 0 }).box;
    const l40 = layoutAt({ row: 0, col: 0 }, "x".repeat(40), { dom: true });
    expect(px(l40.style.left)).toBe(b.left);
    expect(px(l40.style.width)).toBe(40 * 12 + 6 + 2);
    expect(l40.style.whiteSpace).toBe("pre");
    // 50: the measurer says it fits, the textarea says it does not: capped at the edge, wrapped.
    const l50 = layoutAt({ row: 0, col: 0 }, "x".repeat(50), { dom: true });
    expect(px(l50.style.left) + px(l50.style.width)).toBe(600);
    expect(l50.style.whiteSpace).toBe("pre-wrap");
    expect(l50.style.overflowWrap).toBe("anywhere");
    expect(px(l50.style.height)).toBe(2 * 19 + 1 + 1);
    // Long enough to pass the bottom of the view: stops there and scrolls inside.
    const l800 = layoutAt({ row: 0, col: 0 }, "x".repeat(800), { dom: true });
    expect(px(l800.style.top) + px(l800.style.height)).toBe(300);
    expect(l800.style.overflowY).toBe("auto");
    expect(l800.rect.scrolls).toBe(true);
  });

  it("a wrap-text cell keeps its width and grows down", () => {
    const s = { ...plain, wrap: true };
    const b = editorCellOf(grid(), view(), { row: 4, col: 3 }).box;
    const open = layoutAt({ row: 4, col: 3 }, "", { style: s, dom: true });
    expect([px(open.style.left), px(open.style.width), px(open.style.height)]).toEqual([b.left, b.width, b.height]);
    const text = "gói hàng giao trong ngày";
    const l = layoutAt({ row: 4, col: 3 }, text, { style: s, dom: true });
    expect([px(l.style.left), px(l.style.width)]).toEqual([b.left, b.width]);
    expect(l.style.whiteSpace).toBe("pre-wrap");
    expect(px(l.style.height)).toBe(Math.ceil((text.length * 12) / (b.width - 6)) * 19 + 2);
  });

  it("a line break wraps the editor and grows it a line", () => {
    const b = editorCellOf(grid(), view(), { row: 1, col: 0 }).box;
    const l = layoutAt({ row: 1, col: 0 }, "Doanh\n thu", { dom: true });
    expect(l.style.whiteSpace).toBe("pre-wrap");
    expect(px(l.style.height)).toBeGreaterThan(b.height);
  });

  it("partly under the headers: stays on its cell (not its visible part), clipped to its pane", () => {
    const at = { row: 0, col: 1 };
    const b = editorCellOf(grid(), view(30, 10), at).box;
    const l = layoutAt(at, "đường", { v: view(30, 10) });
    expect([px(l.style.left), px(l.style.top), px(l.style.height)]).toEqual([b.left, b.top, b.height]);
    expect(b.top).toBe(10);
    expect(l.style.clipPath).toBe("inset(10px 0 0 0px)");
    expect(l.style.pointerEvents).toBeUndefined();
    expect([l.hidden, l.clipped]).toEqual([false, true]);
    // Left of the pane too.
    const left = layoutAt({ row: 0, col: 0 }, "x", { v: view(30, 10) });
    expect(left.style.clipPath).toBe("inset(10px 0 0 30px)");
  });

  it("scrolled far out of view: clipped away but kept inside the view, so the browser never scrolls to its caret", () => {
    const below = layoutAt({ row: 2, col: 0 }, "đường", { v: view(0, 600) });
    expect(below.hidden).toBe(true);
    expect(below.clipped).toBe(true);
    expect(below.style.clipPath).toBe("inset(50%)");
    expect(below.style.pointerEvents).toBe("none");
    expect([px(below.style.left), px(below.style.top)]).toEqual([40, 20]);
    // Past the right and bottom edges: pulled back inside, at most to the pane's corner.
    const far = layoutAt({ row: 40, col: 20 }, "x", { v: view() });
    expect(far.hidden).toBe(true);
    expect([px(far.style.left), px(far.style.top)]).toEqual([600 - COL, 300 - ROW]);
    // A frozen grid keeps a hidden scrolling cell after the frozen part.
    const frozen = layoutAt({ row: 3, col: 2 }, "x", { geo: grid({ frozenRows: 2, frozenCols: 1 }), v: view(0, 600) });
    expect(frozen.hidden).toBe(true);
    expect(px(frozen.style.top)).toBe(20 + 2 * ROW);
    // Back: shown again on its cell.
    const back = layoutAt({ row: 2, col: 0 }, "đường", { v: view() });
    expect([back.hidden, back.clipped, back.style.clipPath]).toEqual([false, false, "none"]);
  });

  it("a cell past the right or bottom edge is clipped (a key brings it back) without being hidden", () => {
    const l = layoutAt({ row: 0, col: 6 }, "x", { v: { ...view(), width: 580 } });
    expect(l.cell.box.left).toBeLessThan(580);
    expect(l.cell.box.left + l.cell.box.width).toBeGreaterThan(580);
    expect([l.hidden, l.clipped]).toEqual([false, true]);
    expect(l.style.clipPath).toBe("none");
  });
});

describe("editorStandbyStyle", () => {
  const VIEW: ViewState = { scrollLeft: 0, scrollTop: 0, width: 400, height: 200 };
  const at = (row: number, col: number, view = VIEW, geo = grid()) => {
    const s = editorStandbyStyle(editorCellOf(geo, view, { row, col }));
    return [s.left, s.top, s.width, s.height].map(parseFloat);
  };

  it("lies unseen on the cell or its merge", () => {
    expect(at(2, 1)).toEqual([120, 60, 80, 20]);
    const merged = grid({ merges: [{ firstRow: 2, lastRow: 3, firstCol: 1, lastCol: 2 }] });
    expect(at(3, 2, VIEW, merged)).toEqual([120, 60, 160, 40]);
    expect(editorStandbyStyle(editorCellOf(grid(), VIEW, { row: 2, col: 1 }))).toMatchObject({ opacity: "0", pointerEvents: "none" });
  });

  it("stays wholly inside the cell's pane, wherever the cell is", () => {
    expect(at(2, 4)).toEqual([320, 60, 80, 20]); // cut off at the right edge
    expect(at(500, 50)).toEqual([320, 180, 80, 20]);
    const scrolled = { ...VIEW, scrollLeft: 1000, scrollTop: 1000 };
    expect(at(0, 0, scrolled)).toEqual([40, 20, 80, 20]);
    expect(at(5, 5, scrolled, grid({ frozenRows: 1, frozenCols: 1 }))).toEqual([120, 40, 80, 20]);
    const huge = grid({ merges: [{ firstRow: 0, lastRow: 99, firstCol: 0, lastCol: 99 }] });
    expect(at(0, 0, VIEW, huge)).toEqual([40, 20, 360, 180]);
  });

  it("its line fits the field at every height, so it never scrolls inside itself", () => {
    for (const px of [1, 8, 15, 20, 25, 180]) {
      const s = editorStandbyStyle({ ...editorCellOf(grid(), VIEW, { row: 2, col: 1 })!, box: { left: 120, top: 20, width: 80, height: px } });
      const [height, line, font] = [s.height, s.lineHeight, s.fontSize].map(parseFloat);
      expect(height).toBe(px);
      expect(line).toBe(Math.min(px, 20));
      expect(font).toBeLessThan(line * 0.7);
    }
  });

  it("without a cell it has a size all the same, to hold the focus", () => {
    expect(editorStandbyStyle(null)).toMatchObject({ left: "0px", top: "0px", width: "1px", height: "1px" });
  });
});

describe("editorDom", () => {
  it("measures one line 1 px wide at the cell's height, and wrapped text at a width and no height", () => {
    const seen: Array<[EditorMeasureStyle, string]> = [];
    const dom = editorDom(20, (style, read) => (seen.push([style, read]), read === "scrollWidth" ? 77 : 41));
    expect(dom.naturalWidth()).toBe(77);
    expect(dom.wrappedHeight(300)).toBe(41);
    expect(seen).toEqual([
      [editorNaturalStyle(20), "scrollWidth"],
      [editorWrappedStyle(300), "scrollHeight"],
    ]);
    expect(editorNaturalStyle(20)).toEqual({ overflow: "hidden", minWidth: "0px", maxWidth: "none", minHeight: "0px", maxHeight: "none", width: "1px", height: "20px", whiteSpace: "pre", overflowWrap: "normal" });
    expect(editorWrappedStyle(300)).toEqual({ overflow: "hidden", minWidth: "0px", maxWidth: "none", minHeight: "0px", maxHeight: "none", width: "300px", height: "0px", whiteSpace: "pre-wrap", overflowWrap: "anywhere" });
  });

  it("an unknown measurement (0) leaves the measurer to decide", () => {
    const cell = editorCellOf(grid(), view(), { row: 0, col: 0 });
    const look = editorLookOf(plain);
    const dom = editorDom(cell.box.height, () => 0);
    expect(editorRectOf(cell, look, "x".repeat(30), measure, dom)).toEqual(editorRectOf(cell, look, "x".repeat(30), measure));
  });
});

describe("editorMeasurer", () => {
  it("caches a text metrics source; without one, 7 px a character", () => {
    let calls = 0;
    const m = editorMeasurer({ font: "", measureText: (t) => (calls++, { width: t.length * 5 }) });
    expect(m.width("11px Calibri", "abc")).toBe(15);
    expect(m.width("11px Calibri", "abc")).toBe(15);
    expect(calls).toBe(1);
    expect(editorMeasurer(null).width("11px Calibri", "abcd")).toBe(28);
  });
});

describe("keys", () => {
  it("caret keys and IME keys hold the scroll (composing or keyCode 229); typing does not", () => {
    for (const key of ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End", "PageUp", "PageDown"]) expect(holdsEditorScroll({ key, isComposing: false, keyCode: 0 })).toBe(true);
    expect(holdsEditorScroll({ key: "Enter", isComposing: true, keyCode: 13 })).toBe(true);
    expect(holdsEditorScroll({ key: "d", isComposing: false, keyCode: 229 })).toBe(true);
    expect(holdsEditorScroll({ key: "d", isComposing: false, keyCode: 68 })).toBe(false);
  });

  it("a key typed into a clipped editor scrolls its cell back first; modifiers and Escape do not", () => {
    expect(revealsEditorBeforeKey("x", true)).toBe(true);
    expect(revealsEditorBeforeKey("Enter", true)).toBe(true);
    for (const k of ["Shift", "Control", "Alt", "Meta", "CapsLock", "Escape", "Fn"]) expect(revealsEditorBeforeKey(k, true)).toBe(false);
    expect(revealsEditorBeforeKey("x", false)).toBe(false);
  });

  it("a right-click, or Ctrl+click on a Mac, is a secondary press; a left click is not", () => {
    expect(isSecondaryPress({ button: 2, ctrlKey: false })).toBe(true);
    expect(isSecondaryPress({ button: 0, ctrlKey: true })).toBe(true);
    expect(isSecondaryPress({ button: 0, ctrlKey: false })).toBe(false);
    expect(isSecondaryPress({ button: 1, ctrlKey: true })).toBe(false);
  });
});

describe("createEditorScrollLock", () => {
  function clock() {
    let t = 1000;
    return { now: () => t, add: (ms: number) => (t += ms) };
  }
  const arrow229 = { key: "ArrowRight", isComposing: false, keyCode: 229 };

  it("while the editor is open a caret key never scrolls the grid; long after its keyup a scroll is the owner's", () => {
    const c = clock();
    const lock = createEditorScrollLock({ now: c.now });
    lock.keyDown(arrow229, { left: 0, top: 0 });
    lock.keyHandled();
    expect(lock.held()).toEqual({ left: 0, top: 0, until: 1000 + EDITOR_KEY_DOWN_HOLD_MS });
    expect(lock.scrolled(true)).toEqual({ left: 0, top: 0 });
    lock.keyUp();
    expect(lock.held()!.until).toBe(1000 + EDITOR_KEY_SCROLL_HOLD_MS);
    expect(lock.scrolled(true)).toEqual({ left: 0, top: 0 });
    c.add(10_000);
    expect(lock.scrolled(true)).toBeNull();
    expect(lock.held()).toBeNull();
  });

  it("the wheel is never put back, even right after a caret or IME key", () => {
    const lock = createEditorScrollLock({ now: clock().now });
    lock.keyDown(arrow229, { left: 0, top: 0 });
    lock.keyHandled();
    lock.release();
    expect(lock.scrolled(true)).toBeNull();
  });

  it("a held key whose keyup is lost does not lock the grid for good", () => {
    const c = clock();
    const lock = createEditorScrollLock({ now: c.now });
    lock.keyDown(arrow229, { left: 0, top: 0 });
    lock.keyHandled();
    c.add(EDITOR_KEY_DOWN_HOLD_MS - 1);
    expect(lock.scrolled(true)).toEqual({ left: 0, top: 0 });
    c.add(5_000);
    expect(lock.scrolled(true)).toBeNull();
  });

  it("the hold lasts while the key is down (until the editor handled it), and ends when the editor closes", () => {
    const c = clock();
    const lock = createEditorScrollLock({ now: c.now });
    lock.keyDown({ key: "ArrowDown", isComposing: false, keyCode: 40 }, { left: 5, top: 6 });
    expect(lock.held()!.until).toBe(Infinity);
    lock.keyHandled();
    lock.keyHandled(); // a second call keeps the first deadline
    expect(lock.held()!.until).toBe(1000 + EDITOR_KEY_DOWN_HOLD_MS);
    expect(lock.scrolled(false)).toBeNull();
    expect(lock.held()).toBeNull();
  });

  it("typing holds nothing; a keyup without a hold does nothing", () => {
    const lock = createEditorScrollLock({ now: clock().now });
    lock.keyDown({ key: "x", isComposing: false, keyCode: 88 }, { left: 1, top: 2 });
    lock.keyHandled();
    lock.keyUp();
    expect(lock.held()).toBeNull();
    expect(lock.scrolled(true)).toBeNull();
  });

  it("the cell scrolled back for a key: the hold moves to the new position", () => {
    const lock = createEditorScrollLock({ now: clock().now });
    lock.moved({ left: 9, top: 9 }); // nothing held: nothing moves
    expect(lock.held()).toBeNull();
    lock.keyDown(arrow229, { left: 0, top: 600 });
    lock.keyHandled();
    lock.moved({ left: 0, top: 40 });
    expect(lock.scrolled(true)).toEqual({ left: 0, top: 40 });
  });

  it("reads performance.now() on every call by default", () => {
    const lock = createEditorScrollLock();
    lock.keyDown(arrow229, { left: 0, top: 0 });
    lock.keyHandled();
    expect(lock.held()!.until).toBeGreaterThan(0);
    expect(lock.held()!.until).toBeLessThan(Infinity);
  });
});
