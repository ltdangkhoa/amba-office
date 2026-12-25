// Number check, headless: the check opens the bar and marks the differing cells of the shown sheet,
// next and previous walk them across sheets, accepting sends one cell or all as one owner edit with
// its undo step, a new file version checks again while the bar is open, a failed check stays
// closed; plus the rules (cell refs, sorting, marks, the position, the formats) and the races.
import { describe, expect, it, vi } from "vitest";
import type { EditStep } from "./editHistory.js";
import type { NumberCheckResult } from "./editTransport.js";
import {
  cellMarkBoxes,
  createNumberCheck,
  numberCheckCellOf,
  numberCheckFormat,
  numberCheckPosition,
  numberCheckTipParams,
  sheetCellRef,
  sortSheetCells,
  type NumberCheckCell,
} from "./numberCheck.js";
import type { EditWriter } from "./pasteFlow.js";

const result = (o: Partial<NumberCheckResult> = {}): NumberCheckResult => ({
  fileVersion: "v1",
  checked: 5,
  diffs: [
    { sheet: "Sổ", row: 6, col: 2, stored: "2900000", fresh: "3000000" },
    { sheet: "Sổ", row: 2, col: 4, stored: "0", fresh: "50000" },
    { sheet: "Khác", row: 0, col: 0, stored: "a", fresh: "b" },
  ],
  diffTotal: 3,
  unchecked: 1,
  uncheckedCells: [{ cell: "Sổ!F3", reason: "unsupported function GEOMEAN" }],
  skipped: false,
  ...o,
});

const geometry = { boxes: (r: { firstRow: number; firstCol: number }) => [{ left: r.firstCol * 60, top: r.firstRow * 20, width: 60, height: 20 }] };
const view = {} as never;
const tip = (c: NumberCheckCell) => `canvas_numcheck_tip${JSON.stringify(numberCheckTipParams(c))}`;

function setup(o: { file?: string; hasFile?: boolean } = {}) {
  const steps: EditStep[] = [];
  const transport = { numberCheck: vi.fn(async () => result()), acceptRecalculated: vi.fn(), revertOwnerEdit: vi.fn() };
  const writer: EditWriter & { send: ReturnType<typeof vi.fn> } = {
    send: vi.fn(async (call: (b: string) => Promise<{ fileVersion: string }>) => call("base")) as never,
    record: (s) => void steps.push(s),
  };
  const flags = { readOnly: false, editable: true, saving: false };
  let active = 0;
  let selection = { firstRow: 0, lastRow: 0, firstCol: 0, lastCol: 0 };
  const names = ["Sổ", "Khác"];
  const notify = vi.fn();
  const select = vi.fn((row: number, col: number) => (selection = { firstRow: row, lastRow: row, firstCol: col, lastCol: col }));
  const showSheet = vi.fn(async (i: number) => void (active = i));
  const check = createNumberCheck({
    transport,
    writer,
    hasFile: () => o.hasFile ?? true,
    fileName: () => o.file ?? "desk/BCTC.xlsx",
    sheetNames: () => names,
    sheetName: () => names[active],
    activeSheet: () => active,
    showSheet,
    selection: () => selection,
    select,
    reveal: vi.fn(),
    editable: () => flags.editable,
    readOnly: () => flags.readOnly,
    saving: () => flags.saving,
    notify,
  });
  return { check, transport, writer, steps, flags, notify, select, showSheet, active: () => active };
}

describe("rules", () => {
  it("names a cell as Sheet!A1", () => {
    expect(sheetCellRef({ sheet: "BCĐKT", row: 6, col: 2 })).toBe("BCĐKT!C7");
    expect(sheetCellRef({ sheet: "S", row: 0, col: 27 })).toBe("S!AB1");
  });

  it("turns a difference into a marked cell", () => {
    expect(numberCheckCellOf({ sheet: "S", row: 1, col: 2, stored: "1", fresh: "2" })).toEqual({ sheet: "S", row: 1, col: 2, oldText: "1", newText: "2", at: "" });
  });

  it("sorts by sheet position (unknown sheets last, any case), then row, then column", () => {
    const c = (sheet: string, row: number, col: number) => ({ sheet, row, col });
    expect(sortSheetCells([c("x", 0, 0), c("b", 2, 1), c("A", 5, 5), c("b", 2, 0), c("b", 1, 9)], ["a", "B"])).toEqual([c("A", 5, 5), c("b", 1, 9), c("b", 2, 0), c("b", 2, 1), c("x", 0, 0)]);
  });

  it("marks only boxes wider and taller than 2 px, and nothing without a geometry", () => {
    const geo = { boxes: (r: { firstCol: number }) => [{ left: 0, top: 0, width: r.firstCol === 0 ? 2 : 60, height: 20 }] };
    expect(cellMarkBoxes(geo, view, [{ row: 1, col: 0 }, { row: 1, col: 3 }], () => "t")).toEqual([{ left: 0, top: 0, width: 60, height: 20, key: "1:3", title: "t" }]);
    expect(cellMarkBoxes(null, view, [{ row: 1, col: 3 }], () => "t")).toEqual([]);
  });

  it("puts ∅ in the tip for an empty value", () => {
    expect(numberCheckTipParams({ sheet: "S", row: 0, col: 0, oldText: "", newText: "3", at: "" })).toEqual({ stored: "∅", fresh: "3" });
  });

  it("finds the selected difference of the shown sheet, else the cursor", () => {
    const cells = [numberCheckCellOf({ sheet: "S", row: 1, col: 1, stored: "", fresh: "" })];
    const sel = (row: number, col: number) => ({ firstRow: row, lastRow: row, firstCol: col, lastCol: col });
    expect(numberCheckPosition(cells, "s", sel(1, 1), -1)).toBe(0);
    expect(numberCheckPosition(cells, "Other", sel(1, 1), 4)).toBe(4);
    expect(numberCheckPosition(cells, undefined, sel(1, 1), -1)).toBe(-1);
  });

  it("checks .xlsx and .xlsm only", () => {
    expect(numberCheckFormat("a.XLSX")).toBe(true);
    expect(numberCheckFormat("a.xlsm")).toBe(true);
    expect(numberCheckFormat("a.xls")).toBe(false);
    expect(numberCheckFormat("a.csv")).toBe(false);
  });
});

describe("createNumberCheck", () => {
  it("opens the bar with the count and marks the cells of the shown sheet with stored and recalculated values", async () => {
    const { check, transport } = setup();
    expect(check.state().open).toBe(false);
    expect(await check.run()).toBe(true);
    expect(transport.numberCheck).toHaveBeenCalledTimes(1);
    expect(check.state().open).toBe(true);
    expect(check.count()).toBe(3);
    expect(check.unchecked()).toBe(1);
    const marks = check.marks(geometry, view, tip);
    expect(marks.map((m) => m.key)).toEqual(["2:4", "6:2"]);
    expect(marks[1].title).toBe('canvas_numcheck_tip{"stored":"2900000","fresh":"3000000"}');
  });

  it("does not run for another format or without a file, and marks nothing while closed", async () => {
    expect(setup({ file: "a.xls" }).check.checkable()).toBe(false);
    const { check, transport } = setup({ hasFile: false });
    expect(await check.run()).toBe(false);
    expect(transport.numberCheck).not.toHaveBeenCalled();
    expect(check.marks(geometry, view, tip)).toEqual([]);
  });

  it("walks the differences in sheet order and switches sheets", async () => {
    const { check, select, showSheet, active } = setup();
    await check.run();
    await check.next();
    expect(select).toHaveBeenLastCalledWith(2, 4);
    expect(check.position() + 1).toBe(1);
    await check.next();
    expect(select).toHaveBeenLastCalledWith(6, 2);
    await check.next();
    expect(showSheet).toHaveBeenCalledWith(1);
    expect(active()).toBe(1);
    expect(select).toHaveBeenLastCalledWith(0, 0);
    await check.prev();
    expect(showSheet).toHaveBeenLastCalledWith(0);
    expect(select).toHaveBeenLastCalledWith(6, 2);
  });

  it("starts from the last difference on prev before any walk, and does nothing without differences", async () => {
    const { check, select } = setup();
    await check.run();
    await check.prev();
    expect(select).toHaveBeenLastCalledWith(0, 0);
    const empty = setup();
    empty.transport.numberCheck.mockResolvedValue(result({ diffs: [], diffTotal: 0 }));
    await empty.check.run();
    await empty.check.next();
    expect(empty.select).not.toHaveBeenCalled();
  });

  it("accepts the selected cell, then all, each with an undo step that reverts its revision", async () => {
    const { check, transport, steps, notify } = setup();
    transport.acceptRecalculated.mockResolvedValue({ fileVersion: "v2", revisionId: "rev-1", recalculated: 1 });
    transport.revertOwnerEdit.mockResolvedValue({ fileVersion: "v3", revisionId: "r" });
    await check.run();
    expect(await check.accept("current")).toBe(false);
    expect(notify).toHaveBeenLastCalledWith("canvas_numcheck_pick", undefined, true);
    await check.next();
    await check.next();
    expect(await check.accept("current")).toBe(true);
    expect(transport.acceptRecalculated).toHaveBeenLastCalledWith(["Sổ!C7"], "base");
    expect(notify).toHaveBeenLastCalledWith("canvas_numcheck_accepted", { n: 1 });
    expect(await check.accept("all")).toBe(true);
    expect(transport.acceptRecalculated).toHaveBeenLastCalledWith([], "base");
    expect(steps).toHaveLength(2);
    expect(steps[1].cells).toEqual([]);
    expect(steps[1]).toMatchObject({ sheet: "Sổ", wide: true });
    expect(await steps[1].replay!("before")).toBe(true);
    expect(transport.revertOwnerEdit).toHaveBeenCalledWith("rev-1", "base");
    transport.acceptRecalculated.mockResolvedValue({ fileVersion: "v4", revisionId: "rev-2", recalculated: 3 });
    expect(await steps[1].replay!("after")).toBe(true);
    expect(transport.acceptRecalculated).toHaveBeenLastCalledWith([], "base");
    await steps[1].replay!("before");
    expect(transport.revertOwnerEdit).toHaveBeenLastCalledWith("rev-2", "base");
  });

  it("records no step without a revision, and none when the write was refused", async () => {
    const { check, transport, steps, writer } = setup();
    await check.run();
    transport.acceptRecalculated.mockResolvedValue({ fileVersion: "v2", revisionId: null, recalculated: 2 });
    expect(await check.accept("all")).toBe(true);
    writer.send.mockResolvedValueOnce(null);
    expect(await check.accept("all")).toBe(false);
    expect(steps).toHaveLength(0);
    expect(check.state().working).toBe(false);
  });

  it("refuses to accept while the file is read-only, and is off while saving or not editable", async () => {
    const { check, transport, flags, notify } = setup();
    await check.run();
    flags.readOnly = true;
    expect(await check.accept("all")).toBe(false);
    expect(transport.acceptRecalculated).not.toHaveBeenCalled();
    expect(notify).toHaveBeenLastCalledWith("canvas_edit_busy_notice", undefined, true);
    flags.readOnly = false;
    flags.saving = true;
    expect(check.disabled()).toBe(true);
    flags.saving = false;
    flags.editable = false;
    expect(check.disabled()).toBe(true);
    flags.editable = true;
    expect(check.disabled()).toBe(false);
  });

  it("checks again on a new file version while open, and closes on another file", async () => {
    const { check, transport } = setup();
    check.versionChanged("v0", "v1");
    expect(transport.numberCheck).not.toHaveBeenCalled();
    await check.run();
    transport.numberCheck.mockResolvedValue(result({ diffs: [], diffTotal: 0 }));
    check.versionChanged("v2", "v1");
    check.versionChanged("v2", "v2");
    check.versionChanged(undefined, "v2");
    await Promise.resolve();
    await Promise.resolve();
    expect(transport.numberCheck).toHaveBeenCalledTimes(2);
    expect(check.count()).toBe(0);
    expect(check.marks(geometry, view, tip)).toEqual([]);
    check.close();
    expect(check.state()).toEqual({ open: false, running: false, working: false, result: null, cursor: -1 });
  });

  it("drops a check answered after the bar was closed", async () => {
    const { check, transport } = setup();
    let release!: (r: NumberCheckResult) => void;
    transport.numberCheck.mockImplementationOnce(() => new Promise((r) => (release = r)));
    const running = check.run();
    expect(check.state().running).toBe(true);
    check.close();
    release(result());
    await running;
    expect(check.state().result).toBeNull();
    expect(check.state().open).toBe(false);
  });

  it("reports a failed check and stays closed", async () => {
    const { check, transport, notify } = setup();
    transport.numberCheck.mockRejectedValue(new Error("boom"));
    expect(await check.run()).toBe(false);
    expect(check.state().open).toBe(false);
    expect(check.state().running).toBe(false);
    expect(notify).toHaveBeenCalledWith("canvas_numcheck_failed", { error: "boom" }, true);
  });
});
