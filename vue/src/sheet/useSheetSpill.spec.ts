// Which spill the active cell is in, its outline, the dimmed anchor formula and the refused Delete.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { computed, defineComponent, h, ref, shallowRef } from "vue";
import { flushPromises, mount } from "@vue/test-utils";
import { isSpillAnchor as isAnchor, partOfSpill, spillAt, type SpreadsheetSpillRange } from "amba-office-render";
import { useSheetSpill } from "./useSheetSpill";

const api = { read: vi.fn() };

/** What the spills read of the shell. */
const shellOf = (over: { active: object; version?: () => string; geometry?: unknown; selection?: object; editable?: boolean; refuse?: () => void }) =>
  ({
    host: { edit: { readSpills: api.read }, file: { has: () => true, key: () => "f1" }, text: (key: string) => key },
    grid: { layout: computed(() => ({ fileVersion: over.version?.() ?? "v1" })), geometry: shallowRef(over.geometry ?? null), view: ref({}) },
    sel: { active: over.active, usedRange: computed(() => over.selection), usedRanges: computed(() => [over.selection]) },
    editor: { editable: ref(over.editable ?? true), editing: ref(null) },
    currentSheet: ref({ name: "Grid" }),
    showNotice: over.refuse ?? (() => {}),
  }) as never;

const col: SpreadsheetSpillRange = { firstRow: 1, firstCol: 4, lastRow: 3, lastCol: 4, formula: "SEQUENCE(3)" };
const block: SpreadsheetSpillRange = { firstRow: 0, firstCol: 6, lastRow: 1, lastCol: 7, formula: "SORT(A1:B2)" };

describe("spillAt", () => {
  it("finds the spill covering a cell, anchor and spilled cells alike", () => {
    expect(spillAt([col, block], 1, 4)).toBe(col);
    expect(spillAt([col, block], 3, 4)).toBe(col);
    expect(spillAt([col, block], 1, 7)).toBe(block);
    expect(spillAt([col, block], 4, 4)).toBeNull();
    expect(spillAt([col, block], 2, 5)).toBeNull();
    expect(spillAt([], 1, 4)).toBeNull();
  });

  it("tells the anchor from the cells it spilled into", () => {
    expect(isAnchor(col, 1, 4)).toBe(true);
    expect(isAnchor(col, 2, 4)).toBe(false);
  });
});

function setup(ranges: SpreadsheetSpillRange[]) {
  api.read.mockResolvedValue(ranges);
  const active = ref({ row: 0, col: 0 });
  const boxes = vi.fn((r: { firstRow: number; lastRow: number; firstCol: number; lastCol: number }) => [{ left: r.firstCol * 10, top: r.firstRow * 10, width: (r.lastCol - r.firstCol + 1) * 10, height: (r.lastRow - r.firstRow + 1) * 10 }]);
  const version = ref("v1");
  let s!: ReturnType<typeof useSheetSpill>;
  mount(
    defineComponent({
      setup() {
        s = useSheetSpill(shellOf({ active, version: () => version.value, geometry: { boxes } }));
        return () => h("div");
      },
    }),
  );
  return { s, active, boxes, version };
}

describe("useSheetSpill", () => {
  beforeEach(() => api.read.mockReset());

  it("outlines the whole range while the active cell is in a spill, and only then", async () => {
    const { s, active, boxes } = setup([col]);
    await flushPromises();
    expect(api.read).toHaveBeenCalledWith("Grid");
    expect(s.boxes.value).toEqual([]);
    expect(boxes).not.toHaveBeenCalled();
    active.value = { row: 2, col: 4 };
    expect(s.boxes.value).toEqual([{ left: 40, top: 10, width: 10, height: 30 }]);
    active.value = { row: 1, col: 4 };
    expect(s.current.value).toBe(col);
    active.value = { row: 8, col: 8 };
    expect(s.boxes.value).toEqual([]);
  });

  it("shows the anchor's formula for a spilled cell, not for the anchor", async () => {
    const { s, active } = setup([col]);
    await flushPromises();
    active.value = { row: 1, col: 4 };
    expect(s.spilledFormula.value).toBeNull();
    active.value = { row: 3, col: 4 };
    expect(s.spilledFormula.value).toBe("=SEQUENCE(3)");
  });

  it("reads the ranges again for a new file version", async () => {
    const { s, version } = setup([col]);
    await flushPromises();
    expect(s.ranges.value).toHaveLength(1);
    api.read.mockResolvedValue([]);
    version.value = "v2";
    await flushPromises();
    expect(api.read).toHaveBeenCalledTimes(2);
    expect(s.ranges.value).toEqual([]);
  });
});

describe("partOfSpill", () => {
  const at = (firstRow: number, firstCol: number, lastRow = firstRow, lastCol = firstCol) => ({ firstRow, firstCol, lastRow, lastCol });

  it("finds a selection of spilled cells without the anchor", () => {
    expect(partOfSpill([col, block], at(2, 4))).toBe(col);
    expect(partOfSpill([col, block], at(2, 4, 3, 4))).toBe(col);
    expect(partOfSpill([col, block], at(1, 7))).toBe(block);
  });

  it("lets the anchor, a whole spill and cells outside it through", () => {
    expect(partOfSpill([col], at(1, 4))).toBeNull();
    expect(partOfSpill([col], at(1, 4, 3, 4))).toBeNull();
    expect(partOfSpill([col], at(2, 4, 4, 4))).toBeNull();
    expect(partOfSpill([col], at(5, 4))).toBeNull();
    expect(partOfSpill([], at(2, 4))).toBeNull();
  });
});

describe("Delete on a spilled cell", () => {
  beforeEach(() => api.read.mockReset());

  function guarded(selection: { firstRow: number; firstCol: number; lastRow: number; lastCol: number }, editable = true) {
    api.read.mockResolvedValue([col]);
    const refuse = vi.fn();
    let s!: ReturnType<typeof useSheetSpill>;
    mount(
      defineComponent({
        setup() {
          s = useSheetSpill(shellOf({ active: ref({ row: selection.firstRow, col: selection.firstCol }), selection, editable, refuse }));
          return () => h("div");
        },
      }),
    );
    return { s, refuse };
  }
  const del = () => new KeyboardEvent("keydown", { key: "Delete", cancelable: true });

  it("is refused with a notice, as Excel refuses changing part of an array", async () => {
    const { s, refuse } = guarded({ firstRow: 3, firstCol: 4, lastRow: 3, lastCol: 4 });
    await flushPromises();
    const e = del();
    expect(s.handleKey(e)).toBe(true);
    expect(e.defaultPrevented).toBe(true);
    expect(refuse).toHaveBeenCalledTimes(1);
  });

  it("leaves the anchor, other keys and a read-only grid to the usual handlers", async () => {
    const anchor = guarded({ firstRow: 1, firstCol: 4, lastRow: 1, lastCol: 4 });
    const ro = guarded({ firstRow: 3, firstCol: 4, lastRow: 3, lastCol: 4 }, false);
    await flushPromises();
    expect(anchor.s.handleKey(del())).toBe(false);
    expect(ro.s.handleKey(del())).toBe(false);
    expect(anchor.s.handleKey(new KeyboardEvent("keydown", { key: "Backspace" }))).toBe(false);
    expect(anchor.refuse).not.toHaveBeenCalled();
    expect(ro.refuse).not.toHaveBeenCalled();
  });
});
