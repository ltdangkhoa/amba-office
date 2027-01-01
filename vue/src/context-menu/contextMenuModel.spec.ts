import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import { flyoutPlacement, groupCellMenu, inSafeTriangle, type ContextMenuItem } from "./contextMenuModel";

/** Every leaf item (groups replaced by their children), in menu order. */
const flattenItems = (items: ContextMenuItem[]): ContextMenuItem[] => items.flatMap((i) => (i.children?.length ? flattenItems(i.children) : [i]));

const LABELS = { pasteSpecial: "Paste special", insert: "Insert", delete: "Delete", sortFilter: "Sort & filter", freeze: "Freeze", format: "Format", more: "More", numberFormat: "Number format" };
const item = (id: string): ContextMenuItem => ({ id, label: id, run: () => {} });
const FORMAT_IDS = [
  "fmt-general", "fmt-number", "fmt-accounting", "fmt-accounting2", "fmt-percent", "fmt-currency-vnd", "fmt-currency-usd", "fmt-date", "fmt-text",
  "fmt-bold", "fmt-italic", "fmt-merge", "fmt-unmerge", "fmt-clear",
];
const ALL_IDS = [
  "cut", "copy", "copy-values", "find", "edit-cell", "paste", "paste-values",
  "insert-rows-above", "insert-rows-below", "insert-cols-left", "insert-cols-right", "delete-rows", "delete-cols", "clear-contents",
  ...FORMAT_IDS, "comment", "link",
  "sort-asc", "sort-desc", "sort-custom", "filter-toggle", "filter-by-cell", "filter-reapply", "filter-clear-all", "freeze-at", "freeze-row", "freeze-col", "unfreeze",
  "agent-accept", "agent-undo", "export-pdf", "tidy-file",
];

const system = (platform: string) => vi.spyOn(navigator, "platform", "get").mockReturnValue(platform);

describe("groupCellMenu", () => {
  let grouped: ContextMenuItem[];
  let top: ContextMenuItem[];
  beforeAll(() => {
    system("MacIntel");
    grouped = groupCellMenu(ALL_IDS.map(item), LABELS);
    top = grouped.filter((i) => i.section !== "agent");
  });
  afterAll(() => void vi.restoreAllMocks());

  it("keeps every action id reachable, the new ones included", () => {
    expect(flattenItems(grouped).map((i) => i.id).sort()).toEqual([...ALL_IDS].sort());
    for (const id of ["cut", "clear-contents", "comment", "link", ...FORMAT_IDS]) expect(flattenItems(grouped).some((i) => i.id === id), id).toBe(true);
  });

  it("has a short top level in the Excel order, with submenus for the groups", () => {
    expect(top.length).toBeLessThanOrEqual(14);
    expect(top.map((i) => i.id)).toEqual([
      "cut", "copy", "copy-values", "paste", "paste-special",
      "insert-menu", "delete-menu", "clear-contents",
      "format-menu",
      "comment", "link",
      "sort-filter-menu", "freeze-menu", "more-menu",
    ]);
    expect(top.find((i) => i.id === "insert-menu")?.children?.map((i) => i.id)).toEqual(["insert-rows-above", "insert-rows-below", "insert-cols-left", "insert-cols-right"]);
    expect(top.find((i) => i.id === "delete-menu")?.children?.map((i) => i.id)).toEqual(["delete-rows", "delete-cols"]);
    expect(top.find((i) => i.id === "more-menu")?.children?.map((i) => i.id)).toEqual(["find", "edit-cell", "export-pdf", "tidy-file"]);
  });

  it("has the entries for numbers stored as text once, in a group after the clipboard", () => {
    const menu = groupCellMenu([...ALL_IDS, "number-convert", "number-ignore"].map(item), LABELS);
    const ids = flattenItems(menu).map((i) => i.id);
    expect(ids).toHaveLength(ALL_IDS.length + 2);
    expect(new Set(ids).size).toBe(ids.length);
    const at = menu.findIndex((i) => i.id === "number-convert");
    expect(menu.slice(at - 1, at + 3).map((i) => i.id)).toEqual(["paste-special", "number-convert", "number-ignore", "insert-menu"]);
  });

  it("puts an Excel table's own rows and columns into Insert and Delete, after a separator", () => {
    const table = ["table-rows-above", "table-rows-below", "table-cols-left", "table-cols-right", "table-rows-delete", "table-cols-delete"];
    const g = groupCellMenu([...ALL_IDS, ...table].map(item), LABELS);
    const ins = g.find((i) => i.id === "insert-menu")?.children ?? [];
    expect(ins.map((i) => i.id)).toEqual(["insert-rows-above", "insert-rows-below", "insert-cols-left", "insert-cols-right", ...table.slice(0, 4)]);
    expect(ins.find((i) => i.id === "table-rows-above")?.separatorBefore).toBe(true);
    const del = g.find((i) => i.id === "delete-menu")?.children ?? [];
    expect(del.map((i) => i.id)).toEqual(["delete-rows", "delete-cols", "table-rows-delete", "table-cols-delete"]);
    expect(del.find((i) => i.id === "table-rows-delete")?.separatorBefore).toBe(true);
  });

  it("puts Insert ▸ Table… (⌘T) after a separator and the Table Design submenu after Delete", () => {
    const outside = groupCellMenu([...ALL_IDS, "table-create"].map(item), LABELS);
    const ins = outside.find((i) => i.id === "insert-menu")?.children ?? [];
    const create = ins.find((i) => i.id === "table-create");
    expect(create?.separatorBefore).toBe(true);
    expect(create?.shortcut).toBe("⌘T");
    const inside = groupCellMenu([...ALL_IDS, "table-design-menu"].map(item), LABELS);
    const ids = inside.map((i) => i.id);
    expect(ids.indexOf("table-design-menu")).toBe(ids.indexOf("delete-menu") + 1);
  });

  it("puts the number formats in a submenu of Format, then bold and italic, merge, clear formats", () => {
    const format = top.find((i) => i.id === "format-menu")!;
    const kids = format.children!;
    expect(kids.map((i) => i.id)).toEqual(["number-menu", "fmt-bold", "fmt-italic", "fmt-merge", "fmt-unmerge", "fmt-clear"]);
    expect(kids[0].children?.map((i) => i.id)).toEqual(["fmt-general", "fmt-number", "fmt-accounting", "fmt-accounting2", "fmt-percent", "fmt-currency-vnd", "fmt-currency-usd", "fmt-date", "fmt-text"]);
    expect(kids.filter((i) => i.separatorBefore).map((i) => i.id)).toEqual(["fmt-bold", "fmt-merge", "fmt-clear"]);
  });

  it("separates the blocks and hands the review items to the agent section", () => {
    const seps = grouped.filter((i) => i.separatorBefore).map((i) => i.id);
    expect(seps).toEqual(["insert-menu", "format-menu", "comment", "sort-filter-menu"]);
    expect(grouped.filter((i) => i.section === "agent").map((i) => i.id)).toEqual(["agent-accept", "agent-undo"]);
    expect(grouped.slice(-2).every((i) => i.section === "agent")).toBe(true);
  });

  it("right-aligns shortcut hints", () => {
    const hints = Object.fromEntries(top.filter((i) => i.shortcut).map((i) => [i.id, i.shortcut]));
    expect(hints).toEqual({ cut: "⌘X", copy: "⌘C", paste: "⌘V", link: "⌘K" });
  });

  it.each([["MacIntel", "⌘"], ["Win32", "Ctrl+"], ["Linux x86_64", "Ctrl+"]])("names the keys of the system: %s", (platform, mod) => {
    system(platform);
    const all = flattenItems(groupCellMenu([...ALL_IDS, "fmt-underline", "table-create"].map(item), LABELS));
    system("MacIntel");
    expect(Object.fromEntries(all.filter((i) => i.shortcut).map((i) => [i.id, i.shortcut]))).toEqual({
      cut: `${mod}X`, copy: `${mod}C`, paste: `${mod}V`, "table-create": `${mod}T`, "fmt-bold": `${mod}B`, "fmt-italic": `${mod}I`, "fmt-underline": `${mod}U`, link: `${mod}K`, find: `${mod}F`, "edit-cell": "F2",
    });
  });

  it("drops groups with no members (a read-only sheet) and lifts a lone row out of More", () => {
    const readOnly = groupCellMenu(["copy", "copy-values", "find"].map(item), LABELS);
    expect(readOnly.map((i) => i.id)).toEqual(["copy", "copy-values", "find"]);
    expect(readOnly.find((i) => i.id === "find")?.separatorBefore).toBe(true);
    expect(readOnly.find((i) => i.id === "find")?.shortcut).toBe("⌘F");
  });
});

describe("flyoutPlacement", () => {
  const vp = { w: 1000, h: 700 };
  const anchor = { left: 100, top: 100, right: 320, bottom: 130 };

  it("opens to the right, aligned with its row", () => {
    expect(flyoutPlacement(anchor, { w: 200, h: 120 }, vp)).toEqual({ x: 318, y: 94, side: "right" });
  });

  it("flips left when the right has no room", () => {
    const edge = { left: 700, top: 100, right: 920, bottom: 130 };
    const p = flyoutPlacement(edge, { w: 200, h: 120 }, vp);
    expect(p.side).toBe("left");
    expect(p.x + 200).toBeLessThanOrEqual(702);
  });

  it("flips up when there is no room below and stays inside the window", () => {
    const low = { left: 100, top: 640, right: 320, bottom: 670 };
    const p = flyoutPlacement(low, { w: 200, h: 300 }, vp);
    expect(p.y + 300).toBeLessThanOrEqual(vp.h - 8);
    expect(p.y).toBeLessThan(low.top);
    const tiny = flyoutPlacement(low, { w: 200, h: 900 }, { w: 1000, h: 500 });
    expect(tiny.y).toBeGreaterThanOrEqual(8);
  });
});

describe("inSafeTriangle", () => {
  const sub = { left: 320, top: 100, right: 520, bottom: 300 };

  it("keeps the submenu while the pointer heads diagonally toward it", () => {
    expect(inSafeTriangle({ x: 250, y: 110 }, { x: 290, y: 150 }, sub, "right")).toBe(true);
  });

  it("lets go when the pointer drops straight down the parent menu", () => {
    expect(inSafeTriangle({ x: 250, y: 110 }, { x: 250, y: 260 }, sub, "right")).toBe(false);
  });

  it("mirrors for a submenu opened to the left", () => {
    expect(inSafeTriangle({ x: 400, y: 110 }, { x: 360, y: 150 }, { left: 100, top: 100, right: 300, bottom: 300 }, "left")).toBe(true);
  });
});
