import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fakeWorkbook } from "./canvasTestKit.testkit.js";
import { checkTileFormat, NO_FORMAT_VERSION, RENDER_VERSION, TILE_FORMAT_VERSION, TileFormatError } from "./formatVersion.js";
import type { SheetLayoutJson } from "./sheetLayout.js";
import { GridViewer } from "./viewer.js";

const wb = fakeWorkbook([
  { name: "A", cells: [{ row: 0, col: 0, value: "a" }] },
  { name: "B", cells: [{ row: 0, col: 0, value: "b" }] },
]);
const layout = (name: string, formatVersion?: number | null): SheetLayoutJson => {
  const l: SheetLayoutJson = { ...wb.layout(name), sheetIndex: name === "A" ? 0 : 1 };
  if (formatVersion !== undefined) l.formatVersion = formatVersion;
  return l;
};
const fetchTile = (r: [number, number], c: [number, number]) => Promise.resolve(wb.tile("A", r[0], c[0], r[1] - r[0], c[1] - c[0]));

beforeEach(() => {
  vi.stubGlobal("requestAnimationFrame", () => 0);
  vi.stubGlobal("cancelAnimationFrame", () => {});
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation((() => null) as never);
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  document.body.replaceChildren();
});

function mount(first: SheetLayoutJson, onWarning?: (m: string) => void): GridViewer {
  const container = document.createElement("div");
  document.body.appendChild(container);
  return new GridViewer(container, { layout: first, fetchTile, onWarning });
}

describe("tile format version (crate pairing)", () => {
  it("names both versions and what to do when they differ", () => {
    const e = new TileFormatError(1, 2);
    expect(e.message).toBe(`amba-office-render ${RENDER_VERSION} expects tile format 1, got 2: upgrade crate and render together`);
    expect(() => checkTileFormat({ formatVersion: TILE_FORMAT_VERSION + 1 })).toThrow(TileFormatError);
    expect(checkTileFormat({ formatVersion: TILE_FORMAT_VERSION })).toBe(true);
  });

  it("keeps RENDER_VERSION in step with package.json", () => {
    const pkg = JSON.parse(readFileSync(resolve(import.meta.dirname, "../../package.json"), "utf8")) as { version: string };
    expect(RENDER_VERSION).toBe(pkg.version);
  });

  it("refuses a layout of another format in the constructor, reset and updateLayout", () => {
    expect(() => mount(layout("A", TILE_FORMAT_VERSION + 1))).toThrow(/expects tile format 1, got 2/);
    const viewer = mount(layout("A", TILE_FORMAT_VERSION));
    expect(() => viewer.reset(layout("B", 0))).toThrow(TileFormatError);
    expect(() => viewer.updateLayout(layout("A", 7))).toThrow(TileFormatError);
    // Nothing changed: the viewer still shows sheet A and takes a good layout.
    viewer.reset(layout("B", TILE_FORMAT_VERSION));
    viewer.destroy();
  });

  it("tolerates a layout without formatVersion, warning once and only through the hook", () => {
    const warn = vi.fn();
    const console_ = vi.spyOn(console, "warn");
    const viewer = mount(layout("A"), warn);
    viewer.reset(layout("B", null));
    viewer.updateLayout(layout("B"));
    expect(warn).toHaveBeenCalledTimes(1);
    expect(warn).toHaveBeenCalledWith(NO_FORMAT_VERSION);
    viewer.destroy();
    // Without the hook: silent.
    mount(layout("A")).destroy();
    expect(console_).not.toHaveBeenCalled();
  });
});
