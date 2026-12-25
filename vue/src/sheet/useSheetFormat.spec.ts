// The format bar's state over a host in memory: the readout, one write and one undo step per
// action, the painter, the keys, and a host that lacks the calls.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope, nextTick, ref, type EffectScope } from "vue";
import { CELL_FORMAT_READ_DELAY_MS, type CellRect, type SpreadsheetCellFormat } from "amba-office-render";
import { sheetText, useSheetFormat, type SheetFormatOptions } from ".";

const readout: SpreadsheetCellFormat = {
  fontName: "Arial",
  fontSize: 11,
  bold: false,
  italic: false,
  underline: false,
  strike: false,
  fontColor: null,
  fill: null,
  hAlign: "general",
  vAlign: "bottom",
  wrap: false,
  numFormat: "0.00",
  numberKind: "number",
  merged: null,
  cellStyle: "Normal",
  styles: [],
};
const rect = (firstRow: number, firstCol: number, lastRow = firstRow, lastCol = firstCol): CellRect => ({ firstRow, firstCol, lastRow, lastCol });
const key = (k: string, more: KeyboardEventInit = {}) => new KeyboardEvent("keydown", { key: k, metaKey: true, cancelable: true, ...more });

let scope: EffectScope;
beforeEach(() => {
  vi.useFakeTimers();
  scope = effectScope();
});
afterEach(() => {
  scope.stop();
  vi.useRealTimers();
  document.body.innerHTML = "";
});

function make(over: Partial<SheetFormatOptions["edit"]> = {}, locale = "en") {
  const active = ref({ row: 1, col: 2 });
  const ranges = ref([rect(1, 2)]);
  const file = ref("f1");
  const state = { editable: ref(true), readOnly: ref(false), editing: ref<unknown>(null), saving: ref(false) };
  let revision = 0;
  const calls = {
    readCellFormat: vi.fn(async () => ({ ...readout })),
    previewNumberFormat: vi.fn(async (_s: string, _r: number, _c: number, code: string) => ({ text: code }) as never),
    format: vi.fn(async () => ({ fileVersion: "v2", revisionId: `r${++revision}`, cleared: 0 }) as never),
    revertOwnerEdit: vi.fn(async () => ({ fileVersion: "v3", revisionId: "u1" })),
  };
  const steps: Array<{ replay?: (side: "before" | "after") => Promise<boolean> }> = [];
  const said: string[] = [];
  const bar = scope.run(() =>
    useSheetFormat({
      editor: { ...state, send: (call) => call("v1"), record: (s) => void steps.push(s as never) },
      edit: { ...calls, ...over },
      file: { has: () => true, key: () => file.value },
      sheetName: () => "Data",
      locale: () => locale,
      active: () => active.value,
      selection: () => ranges.value[ranges.value.length - 1],
      selections: () => ranges.value,
      fileVersion: () => "v1",
      text: sheetText,
      notify: (k, p) => void said.push(sheetText(k, p)),
    }),
  )!;
  const control = (id: string) => bar.controls.value.find((c) => c.id === id) as { active?: boolean; dblValue?: string };
  return { bar, calls, state, active, ranges, file, steps, said, control };
}
const settle = () => vi.advanceTimersByTimeAsync(CELL_FORMAT_READ_DELAY_MS);

describe("useSheetFormat", () => {
  it("reads the active cell once it rests, and again in another file", async () => {
    const { bar, calls, active, file } = make();
    active.value = { row: 4, col: 0 };
    await nextTick();
    active.value = { row: 5, col: 0 };
    await settle();
    expect(calls.readCellFormat.mock.calls).toEqual([["Data", 5, 0, "en"]]);
    expect(bar.format.value?.fontName).toBe("Arial");
    file.value = "f2";
    await settle();
    expect(calls.readCellFormat).toHaveBeenCalledTimes(2);
  });

  it("the size has the person's decimal sign", async () => {
    const { control } = make({ readCellFormat: vi.fn(async () => ({ ...readout, fontSize: 10.5 })) }, "vi");
    await settle();
    expect(control("size")).toMatchObject({ value: "10,5" });
  });

  it("formats every selected range in one write with one undo step", async () => {
    const { bar, calls, ranges, steps, control } = make();
    await settle();
    ranges.value = [rect(0, 0, 2, 1), rect(5, 3)];
    expect(await bar.run("bold")).toBe(true);
    expect(calls.format.mock.calls).toEqual([["Data", ranges.value, { kind: "style", style: { bold: true } }, "v1"]]);
    expect(control("bold").active).toBe(true);
    expect(steps).toHaveLength(1);
    await steps[0].replay!("before");
    expect(calls.revertOwnerEdit).toHaveBeenLastCalledWith("r1", "v1");
    await steps[0].replay!("after");
    await steps[0].replay!("before");
    expect(calls.format).toHaveBeenCalledTimes(2);
    expect(calls.revertOwnerEdit).toHaveBeenLastCalledWith("r2", "v1");
  });

  it("says how many values a merge cleared", async () => {
    const { bar, said } = make({ format: vi.fn(async () => ({ fileVersion: "v2", revisionId: "r1", cleared: 3 }) as never) });
    await bar.run("merge");
    expect(said).toEqual([sheetText("fmt_merged_cleared", { n: 3 })]);
  });

  it("takes the format keys, and refuses them while the file is read-only", async () => {
    const { bar, calls, state, said } = make();
    expect(bar.handleKey(key("b"))).toBe(true);
    await settle();
    expect(calls.format).toHaveBeenCalledTimes(1);
    state.readOnly.value = true;
    expect(bar.disabled.value).toBe(true);
    expect(bar.handleKey(key("i"))).toBe(true);
    await settle();
    expect(calls.format).toHaveBeenCalledTimes(1);
    expect(said).toEqual([sheetText("canvas_edit_busy_notice")]);
  });

  it("opens the code dialog, shows the cell under a code and writes it", async () => {
    const { bar, calls } = make();
    await settle();
    await bar.run("number", "custom");
    expect(bar.customCode.value).toBe("0.00");
    expect(await bar.previewCode("0.0")).toEqual({ text: "0.0" });
    await bar.applyCustom("0.0");
    expect(bar.customCode.value).toBeNull();
    expect(calls.format).toHaveBeenLastCalledWith("Data", [rect(1, 2)], { kind: "style", style: { num_format: "0.0" } }, "v1");
  });
});

describe("the format painter", () => {
  const press = (on: Element) => on.dispatchEvent(new Event("pointerdown", { bubbles: true }));
  const release = (on: Element) => on.dispatchEvent(new Event("pointerup", { bubbles: true }));
  /** The grid and the bar with a button in it. */
  function page() {
    document.body.innerHTML = '<div id="grid" class="canvas-scroller"></div><div class="office-format-bar"><button></button></div>';
    return { grid: document.querySelector("#grid")!, button: document.querySelector("button")! };
  }

  it("ignores a release whose press began on the bar, then paints the next selection", async () => {
    const { grid, button } = page();
    const { bar, calls, ranges, said, control } = make();
    await settle();
    expect(control("painter")).toMatchObject({ active: false, dblValue: "lock" });
    await bar.run("painter");
    press(button);
    release(button);
    await settle();
    expect(calls.format).not.toHaveBeenCalled();
    expect(control("painter").active).toBe(true);
    expect(said).toEqual([sheetText("fmt_painter_armed")]);

    press(grid);
    ranges.value = [rect(7, 0, 8, 1)];
    release(grid);
    await settle();
    expect(calls.format.mock.calls).toEqual([["Data", [rect(7, 0, 8, 1)], { kind: "copyFormat", from: rect(1, 2) }, "v1"]]);
    expect(bar.painter.value).toBeNull();
  });

  it("stays armed after a double-click until Esc", async () => {
    const { grid } = page();
    const { bar, calls } = make();
    await bar.run("painter", "lock");
    for (let i = 0; i < 2; i++) {
      press(grid);
      release(grid);
      await settle();
    }
    expect(calls.format).toHaveBeenCalledTimes(2);
    bar.handleKey(new KeyboardEvent("keydown", { key: "Escape" }));
    expect(bar.painter.value).toBeNull();
  });
});

describe("a host without the format calls", () => {
  it.each([{ format: undefined }, { readCellFormat: undefined }])("has no bar, keys or reads without %o", async (lacks) => {
    const { bar, calls } = make(lacks);
    await settle();
    expect(bar.visible.value).toBe(false);
    expect(bar.handleKey(key("b"))).toBe(false);
    expect(await bar.run("bold")).toBe(false);
    expect(bar.format.value).toBeNull();
    expect(calls.format).not.toHaveBeenCalled();
    expect(calls.readCellFormat).not.toHaveBeenCalled();
  });

  it("keeps the code dialog without a sample when only the preview is missing", async () => {
    const { bar } = make({ previewNumberFormat: undefined });
    await settle();
    expect(bar.visible.value).toBe(true);
    expect(await bar.previewCode("0.0")).toBeNull();
  });
});
