import { describe, expect, it, vi } from "vitest";
import { fakeWorkbook } from "./canvasTestKit.testkit.js";
import { cellMatches, findInTiles } from "./gridFind.js";
import { tsvField } from "./gridSelection.js";
import { cellA1, colLetters, rangeA1 } from "./sheetLayout.js";
import { SheetTabs } from "./tabs.js";
import { decodeTile } from "./tileCodec.js";
import { TileStore } from "./tiles.js";
import { GRID_CACHE_SIZE, TILE_COLS, TILE_ROWS, type Span } from "./viewerTypes.js";

const tick = () => new Promise((r) => setTimeout(r, 0));

describe("tile store (VIEWER-070-TS)", () => {
  const wb = fakeWorkbook([{ name: "S", cells: [{ row: 70, col: 40, value: "x" }] }]);
  const store = (fetchTile = vi.fn((r: Span, c: Span) => Promise.resolve(wb.tile("S", r[0], c[0], r[1] - r[0], c[1] - c[0])))) => {
    const changed = vi.fn();
    const error = vi.fn();
    return { s: new TileStore({ fetchTile, changed, error }, 100_000, 1_000), fetchTile, changed, error };
  };

  it("fetches each block once, in the order asked, clamped to the sheet", async () => {
    const { s, fetchTile, changed } = store();
    s.want([{ r0: 60, r1: 70, c0: 30, c1: 40 }]);
    expect(fetchTile.mock.calls.map((c) => [c[0], c[1]])).toEqual([
      [[0, 64], [0, 32]],
      [[0, 64], [32, 64]],
      [[64, 128], [0, 32]],
    ]);
    await tick();
    s.want([{ r0: 60, r1: 70, c0: 30, c1: 40 }]);
    await tick();
    expect(fetchTile).toHaveBeenCalledTimes(4);
    expect(s.source.cellAt(70, 40)?.cell.text).toBe("x");
    expect(changed).toHaveBeenCalled();
  });

  it("keeps the LRU within its size and drops the least recently used tile", async () => {
    const { s } = store();
    for (let i = 0; i < GRID_CACHE_SIZE + 5; i++) {
      s.want([{ r0: i * TILE_ROWS, r1: i * TILE_ROWS, c0: 0, c1: 0 }]);
      await tick();
      if (i >= 1) s.tileAt(0, 0); // block 0 stays in use
    }
    expect([...s.loaded()].length).toBe(GRID_CACHE_SIZE);
    expect(s.tileAt(0, 0)).toBeDefined();
    expect(s.tileAt(TILE_ROWS, 0)).toBeUndefined();
    expect(s.decoded).toBe(GRID_CACHE_SIZE + 5);
  });

  it("reports a failed block once and does not fetch it again until cleared", async () => {
    const { s, error, fetchTile } = store(vi.fn(() => Promise.reject(new Error("io"))));
    s.want([{ r0: 0, r1: 0, c0: 0, c1: 0 }]);
    await tick();
    s.want([{ r0: 0, r1: 0, c0: 0, c1: TILE_COLS - 1 }]);
    await tick();
    expect(error).toHaveBeenCalledTimes(1);
    expect(fetchTile).toHaveBeenCalledTimes(1);
    s.clear(10, 10);
    s.want([{ r0: 0, r1: 0, c0: 0, c1: 0 }]);
    expect(fetchTile).toHaveBeenCalledTimes(2);
    expect(fetchTile.mock.calls[1].slice(0, 2)).toEqual([[0, 10], [0, 10]]);
  });

  it("an answer arriving after clear is dropped", async () => {
    let release = () => {};
    const fetchTile = vi.fn((r: Span, c: Span) => new Promise<ArrayBuffer | Uint8Array>((res) => (release = () => res(wb.tile("S", r[0], c[0], r[1] - r[0], c[1] - c[0])))));
    const { s, changed } = store(fetchTile);
    s.want([{ r0: 0, r1: 0, c0: 0, c1: 0 }]);
    s.clear(100, 100);
    release();
    await tick();
    expect([...s.loaded()].length).toBe(0);
    expect(changed).not.toHaveBeenCalled();
  });
});

describe("find over loaded tiles and copy text", () => {
  it("matches NFC-folded text, case-insensitive unless asked, whole cell on request", () => {
    expect(cellMatches("Tiếng Việt", "VIỆT")).toBe(true);
    expect(cellMatches("Tiếng Việt", "VIỆT", { caseSensitive: true })).toBe(false);
    // Decomposed "ệ" finds the composed one.
    expect(cellMatches("Việt", "Việt")).toBe(true);
    expect(cellMatches("abc", "ab", { wholeCell: true })).toBe(false);
    expect(cellMatches("abc", "")).toBe(false);
  });

  it("returns row-major matches across tiles", () => {
    const wb = fakeWorkbook([{ name: "S", cells: [{ row: 70, col: 1, value: "ab" }, { row: 2, col: 40, value: "ab" }, { row: 2, col: 3, value: "xab" }] }]);
    const t1 = decodeTile(wb.tile("S", 64, 0, 64, 32));
    const t2 = decodeTile(wb.tile("S", 0, 32, 64, 32));
    const t3 = decodeTile(wb.tile("S", 0, 0, 64, 32));
    expect(findInTiles([t1, t2, t3], "AB")).toEqual([{ row: 2, col: 3 }, { row: 2, col: 40 }, { row: 70, col: 1 }]);
  });

  it("quotes TSV fields as Excel does and names cells in A1", () => {
    expect(tsvField("a")).toBe("a");
    expect(tsvField('say "hi"')).toBe('"say ""hi"""');
    expect(tsvField("a\nb")).toBe('"a\nb"');
    expect(colLetters(28)).toBe("AB");
    expect(cellA1(0, 0)).toBe("A1");
    expect(rangeA1({ firstRow: 0, firstCol: 0, lastRow: 4, lastCol: 2 })).toBe("A1:C5");
  });
});

describe("SheetTabs", () => {
  it("builds a tablist of buttons from the names and calls back on click and arrow keys", () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const onChange = vi.fn();
    const tabs = new SheetTabs(container, { names: ["Q1", "<b>Q2</b>", "Q3"], onChange });
    const el = tabs.element;
    expect(el.getAttribute("role")).toBe("tablist");
    const buttons = [...el.querySelectorAll("button")];
    expect(buttons.map((b) => b.textContent)).toEqual(["Q1", "<b>Q2</b>", "Q3"]);
    expect(el.querySelector("b")).toBeNull();
    expect(buttons.map((b) => b.getAttribute("aria-selected"))).toEqual(["true", "false", "false"]);
    buttons[1].click();
    expect(onChange).toHaveBeenLastCalledWith(1, "<b>Q2</b>");
    buttons[1].click();
    expect(onChange).toHaveBeenCalledTimes(1);
    el.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    expect(onChange).toHaveBeenLastCalledWith(2, "Q3");
    expect(document.activeElement).toBe(buttons[2]);
    el.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    expect(tabs.index()).toBe(0);
    tabs.setNames(["A"]);
    expect(el.children.length).toBe(1);
    tabs.destroy();
    expect(container.children.length).toBe(0);
  });
});
