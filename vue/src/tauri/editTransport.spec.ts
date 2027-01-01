import { beforeEach, describe, expect, it, vi } from "vitest";
import { computed, ref } from "vue";
import { editTransport as transportOf } from "./editTransport";
import type { Office } from "./office";
import { wordsOf } from "./words";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));

const words = wordsOf(computed(() => ({})));
const { t } = words;
const editTransport = (o: { file: { id: string; format: string }; locale: () => string }) =>
  transportOf({ ...words, file: o.file, locale: ref(o.locale()), signature: () => t("author_default") } as unknown as Office);
const edit = editTransport({ file: { id: "f1", format: "xlsx" }, locale: () => "vi" });
const written = { fileVersion: "2:9", revisionId: "r1", cells: [], recalculated: 3, wrapped: false };

beforeEach(() => {
  invoke.mockReset();
});

describe("editTransport", () => {
  it("writes on the version the caller read", async () => {
    invoke.mockResolvedValue(written);
    const cells = [{ row: 0, col: 1, value: "5" }];
    expect(await edit.writeCells("Data", cells, "1:2")).toEqual(written);
    expect(invoke).toHaveBeenCalledWith("plugin:amba-office-tauri|edit_cells", { id: "f1", sheet: "Data", cells, base: "1:2", locale: "vi" });
  });

  it("reads the list rule of a cell and checks a value in the person's language", async () => {
    invoke.mockResolvedValue(null);
    await edit.readValidationList!("Data", 2, 1);
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|validation_list", { id: "f1", sheet: "Data", at: { row: 2, col: 1 }, locale: "vi" });
    await edit.listAccepts!("Data", 2, 1, "Red", "en");
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|validation_list_accepts", { id: "f1", sheet: "Data", at: { row: 2, col: 1 }, value: "Red", locale: "en" });
  });

  it("keeps the kind and the version of a conflict", async () => {
    invoke.mockRejectedValue({ kind: "conflict", code: "conflict", message: "raw", currentVersion: "3:4" });
    await expect(edit.writeCells("Data", [], "1:2")).rejects.toMatchObject({ kind: "conflict", currentVersion: "3:4" });
  });

  it("leaves the reason of a refused binary save as it is: the editor reads its code", async () => {
    invoke.mockRejectedValue({ kind: "invalid", code: "xls_edit_unsupported", message: "xls_edit_unsupported: why", currentVersion: null });
    await expect(edit.writeCells("Data", [], "1:2")).rejects.toMatchObject({ kind: "invalid", message: "xls_edit_unsupported: why" });
  });

  it("leaves the reasons the editor words itself, and words every other one", async () => {
    const said = async (message: string, code: string) => {
      invoke.mockRejectedValue({ kind: "invalid", code, message, currentVersion: null });
      return edit.writeCells("Data", [], "1:2").catch((e: { message: string }) => e.message);
    };
    for (const known of ["cut refused [table]: part of 'T1'", "inserting cells (shift down) cuts through merged cells", "package_too_large: 300 MB", "ops[0]: sort refused [merged]: A1:B2", "filter refused [table]: T1", "the rows are hidden by a filter"]) expect(await said(known, "edit")).toBe(known);
    expect(await said("english words", "merged_part")).toBe(t("error_merged_part"));
    const log = vi.spyOn(console, "error").mockImplementation(() => {});
    expect(await said("english words", "a_new_code")).toBe(t("error_invalid"));
    invoke.mockRejectedValue("lost");
    await expect(edit.revertOwnerEdit("r1", "1:2")).rejects.toEqual({ kind: "failed", message: t("error_failed") });
    expect(log).toHaveBeenCalledWith(expect.any(String), "lost");
    log.mockRestore();
  });

  it("undoes a revision", async () => {
    invoke.mockResolvedValue({ fileVersion: "3:9", revisionId: "r2" });
    expect(await edit.revertOwnerEdit("r1", "2:9")).toEqual({ fileVersion: "3:9", revisionId: "r2" });
    expect(invoke).toHaveBeenCalledWith("plugin:amba-office-tauri|undo", { id: "f1", revision: "r1", base: "2:9" });
  });

  it("sends a paste with its formats, merged cells and cut", async () => {
    const area = { firstRow: 4, firstCol: 1, lastRow: 5, lastCol: 2 };
    const done = { fileVersion: "2:9", revisionId: "r1", area, cells: 1, recalculated: 3 };
    invoke.mockResolvedValue(done);
    const cells = [{ row: 4, col: 2, value: "=A1", from: [0, 1] as [number, number], styleFrom: "Data!B1" }];
    const cut = { sheet: "Data", firstRow: 0, firstCol: 1, lastRow: 0, lastCol: 1 };
    expect(await edit.paste("Data", cells, [area], false, "1:2", cut)).toEqual(done);
    expect(invoke).toHaveBeenCalledWith("plugin:amba-office-tauri|paste", { id: "f1", sheet: "Data", block: { cells, merges: [area], valuesOnly: false, cut }, base: "1:2", locale: "vi" });
  });

  it("writes nothing for an empty paste", async () => {
    await expect(edit.paste("Data", [], [], false, "1:2")).rejects.toMatchObject({ kind: "invalid", message: t("paste_empty") });
    expect(invoke).not.toHaveBeenCalled();
  });

  it("fills, shows what a fill gives, and writes a fill again", async () => {
    invoke.mockResolvedValue({});
    const source = { firstRow: 0, firstCol: 0, lastRow: 1, lastCol: 0 };
    const target = { ...source, lastRow: 5 };
    const drag = { source, target, toggle: true };
    await edit.fill!("Data", { ...source, more: 1 } as typeof source, target, true, "1:2");
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|fill", { id: "f1", sheet: "Data", drag, base: "1:2" });
    await edit.previewFill!("Data", source, target, true);
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|fill_preview", { id: "f1", sheet: "Data", drag, locale: "vi" });
    const cells = [{ row: 2, col: 0, value: 3, style: 0 }];
    await edit.putCells!("Data", cells, "1:2");
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|put_cells", { id: "f1", sheet: "Data", cells, base: "1:2" });
  });

  it("clears the ranges of a selection, without what else a selection holds", async () => {
    invoke.mockResolvedValue({});
    const area = { firstRow: 0, firstCol: 0, lastRow: 1, lastCol: 0 };
    await edit.clearContents!("Data", [{ ...area, whole: "rows" } as typeof area], "1:2");
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|clear", { id: "f1", sheet: "Data", areas: [area], base: "1:2" });
  });

  it("formats plain ranges, and reads a format in the person's language", async () => {
    invoke.mockResolvedValue({});
    const area = { firstRow: 0, firstCol: 0, lastRow: 1, lastCol: 0 };
    const picked = { ...area, whole: "cols" } as typeof area;
    await edit.format!("Data", [picked], { kind: "copyFormat", from: picked }, "1:2");
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|format", { id: "f1", sheet: "Data", areas: [area], action: { kind: "copyFormat", from: area }, base: "1:2" });
    await edit.readCellFormat!("Data", 2, 1);
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|cell_format", { id: "f1", sheet: "Data", at: { row: 2, col: 1 }, locale: "vi" });
    await edit.previewNumberFormat!("Data", 2, 1, "0.0", "en");
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|number_preview", { id: "f1", sheet: "Data", at: { row: 2, col: 1 }, code: "0.0", locale: "en" });
  });

  it("reads the figures of plain ranges", async () => {
    invoke.mockResolvedValue({});
    const area = { firstRow: 0, firstCol: 0, lastRow: 1, lastCol: 0 };
    await edit.readSelectionStats!("Data", [{ ...area, whole: "cols" } as typeof area], "en");
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|stats", { id: "f1", sheet: "Data", areas: [area], locale: "en" });
  });

  it("moves cells in .xlsx only", async () => {
    invoke.mockResolvedValue({});
    const area = { firstRow: 0, firstCol: 0, lastRow: 1, lastCol: 0 };
    await edit.shiftCells!("Data", area, "down", "1:2");
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|shift_cells", { id: "f1", sheet: "Data", area, shift: "down", base: "1:2" });
    for (const format of ["xls", "xlsb"]) expect(editTransport({ file: { id: "f1", format }, locale: () => "vi" }).shiftCells).toBeUndefined();
  });

  it("sorts plain ranges, and plans in the person's language", async () => {
    invoke.mockResolvedValue({});
    const area = { firstRow: 0, firstCol: 0, lastRow: 4, lastCol: 2 };
    const picked = { ...area, whole: "cols" } as typeof area;
    await edit.planSort!("Data", picked, 2, 1);
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|sort_plan", { id: "f1", sheet: "Data", selection: area, at: { row: 2, col: 1 }, locale: "vi" });
    await edit.sort!("Data", picked, 1, true, false, "1:2");
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|sort", { id: "f1", sheet: "Data", sort: { range: area, keyCol: 1, descending: true, header: false }, base: "1:2" });
    await edit.sortLevels!("Data", picked, [{ col: 1, descending: true }, { col: 0, descending: false }], true, "1:2");
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|sort", { id: "f1", sheet: "Data", sort: { range: area, keyCol: 1, descending: true, then: [{ col: 0, descending: false }], header: true }, base: "1:2" });
  });

  it("filters on the day this computer shows, the sheet's own filter or a table's", async () => {
    vi.useFakeTimers({ now: new Date(2026, 0, 31, 23, 59) });
    try {
      invoke.mockResolvedValue({});
      const today = { year: 2026, month: 1, day: 31 };
      const area = { firstRow: 0, firstCol: 0, lastRow: 4, lastCol: 2 };
      await edit.readFilters!("Data");
      expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|filters", { id: "f1", sheet: "Data" });
      await edit.readFilterValues!("Data", 1);
      expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|filter_values", { id: "f1", sheet: "Data", table: null, col: 1, reader: { locale: "vi", today } });
      await edit.filter!("Data", { kind: "on", selection: { ...area, whole: "rows" } as typeof area, row: 0, col: 1 }, "1:2");
      expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|filter", { id: "f1", sheet: "Data", table: null, action: { kind: "on", selection: area, row: 0, col: 1 }, reader: { locale: "vi", today }, base: "1:2" });
      const month = { kind: "rule", col: 2, dynamic: { type: "thisMonth" } } as const;
      await edit.filter!("Data", month, "1:2", "en", "Stock");
      expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|filter", { id: "f1", sheet: "Data", table: "Stock", action: month, reader: { locale: "en", today }, base: "1:2" });
    } finally {
      vi.useRealTimers();
    }
  });

  it("replaces in one cell or in every match, in the person's language", async () => {
    invoke.mockResolvedValue({});
    const options = { matchCase: false, entireCell: true, lookIn: "values", within: "workbook" } as const;
    await edit.replaceFind!("Data", "a", options);
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|replace_find", { id: "f1", sheet: "Data", find: "a", options, locale: "vi" });
    await edit.replace!("Data", "a", "b", options, null, "1:2", "en");
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|replace", { id: "f1", sheet: "Data", replace: { find: "a", with: "b", options, cell: null }, base: "1:2", locale: "en" });
    await edit.replace!("Data", "a", "b", options, { row: 2, col: 1, more: 1 } as { row: number; col: number }, "1:2");
    expect(invoke.mock.lastCall![1].replace.cell).toEqual({ row: 2, col: 1 });
  });

  it("changes tables on plain ranges", async () => {
    invoke.mockResolvedValue({});
    const range = { firstRow: 0, firstCol: 0, lastRow: 4, lastCol: 2 };
    const picked = { ...range, whole: "cols" } as typeof range;
    const sent = async (call: Promise<unknown>) => {
      await call;
      const [command, { table, change, ...rest }] = invoke.mock.lastCall!;
      expect([command, rest]).toEqual(["plugin:amba-office-tauri|change_table", { id: "f1", sheet: "Data", base: "1:2" }]);
      return [table, change];
    };
    expect(await sent(edit.addTableRow!("Data", "T", "1:2"))).toEqual(["T", { kind: "addRow" }]);
    expect(await sent(edit.expandTable!("Data", "T", 5, 1, "1:2"))).toEqual(["T", { kind: "expand", row: 5, col: 1 }]);
    expect(await sent(edit.expandTableRange!("Data", "T", picked, "1:2"))).toEqual(["T", { kind: "expandRange", range }]);
    expect(await sent(edit.fillTableColumn!("Data", "T", 1, 2, true, "1:2"))).toEqual(["T", { kind: "fillColumn", row: 1, col: 2, overwrite: true }]);
    expect(await sent(edit.insertTableRows!("Data", "T", 1, 2, 3, true, "1:2"))).toEqual(["T", { kind: "insertRows", row: 1, col: 2, count: 3, below: true }]);
    expect(await sent(edit.deleteTableRows!("Data", "T", picked, "1:2"))).toEqual(["T", { kind: "deleteRows", range }]);
    expect(await sent(edit.insertTableColumns!("Data", "T", 1, 2, 3, false, "1:2"))).toEqual(["T", { kind: "insertColumns", row: 1, col: 2, count: 3, right: false }]);
    expect(await sent(edit.deleteTableColumns!("Data", "T", picked, true, "1:2"))).toEqual(["T", { kind: "deleteColumns", range, allowRefErrors: true }]);
    expect(await sent(edit.setTableOptions!("Data", "T", { totalsRow: true }, "1:2"))).toEqual(["T", { kind: "options", options: { totalsRow: true } }]);
    expect(await sent(edit.createTable!("Data", picked, false, "1:2"))).toEqual(["", { kind: "create", range, hasHeaders: false }]);
    expect(await sent(edit.convertTableToRange!("Data", "T", "1:2"))).toEqual(["T", { kind: "convertToRange" }]);
    expect(await sent(edit.resizeTable!("Data", "T", picked, "1:2"))).toEqual(["T", { kind: "resize", range }]);
  });

  it("names formulas that would break to the editor, which asks the person, and to nobody else", async () => {
    const range = { firstRow: 0, firstCol: 0, lastRow: 4, lastCol: 2 };
    const message = "ops[0]: 2 formulas would become #REF!";
    invoke.mockRejectedValue({ kind: "invalid", code: "edit", message, currentVersion: null });
    await expect(edit.deleteTableColumns!("Data", "T", range, false, "1:2")).rejects.toMatchObject({ message });
    await expect(edit.deleteTableColumns!("Data", "T", range, true, "1:2")).rejects.toMatchObject({ message: t("error_edit") });
    await expect(edit.deleteTableRows!("Data", "T", range, "1:2")).rejects.toMatchObject({ message: t("error_edit") });
  });

  it("changes objects and charts by their place, and leaves the reason of a bad link to its box", async () => {
    invoke.mockResolvedValue({});
    const at = { row: 1, col: 1, dx: 0, dy: 0 };
    const to = { from: at, to: at, x: 1, y: 2, width: 3, height: 4 };
    const link = { url: "https://example.com" };
    const args = { id: "f1", sheet: "Data", anchor: 2, base: "1:2" };
    await edit.moveDrawing!("Data", 2, to, "1:2");
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|change_object", { ...args, change: { kind: "move", to } });
    await edit.deleteDrawing!("Data", 2, "1:2");
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|change_object", { ...args, change: { kind: "delete" } });
    await edit.setDrawingLink!("Data", 2, null, "1:2");
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|change_object", { ...args, change: { kind: "link", link: null } });
    await edit.editChart!("Data", 2, { op: "set_chart_type", type: "line" }, "1:2");
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|edit_chart", { ...args, edit: { op: "set_chart_type", type: "line" } });
    const bad = "edit: bad drawing link: no address";
    invoke.mockRejectedValue({ kind: "invalid", code: "edit", message: bad, currentVersion: null });
    await expect(edit.setDrawingLink!("Data", 2, link, "1:2")).rejects.toMatchObject({ message: bad });
    invoke.mockRejectedValue({ kind: "invalid", code: "chart_edit", message: "english words", currentVersion: null });
    await expect(edit.editChart!("Data", 2, { op: "set_chart_title", text: "" }, "1:2")).rejects.toMatchObject({ message: t("error_chart_edit") });
  });

  it("changes notes and pivots, and leaves a refused pivot's code and values to the editor", async () => {
    invoke.mockResolvedValue({});
    await edit.editNote!("Data", 1, 2, { kind: "deleteComment" }, "1:2");
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|edit_note", { id: "f1", sheet: "Data", at: { row: 1, col: 2 }, edit: { kind: "deleteComment" }, author: t("author_default"), base: "1:2" });
    await edit.refreshPivot!("Data", null, "1:2");
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|refresh_pivot", { id: "f1", sheet: "Data", name: null, base: "1:2" });
    const refused = { kind: "invalid", code: "unknown_field", message: "pivot_create_refused[unknown_field]: …", params: { name: "X" }, currentVersion: null };
    invoke.mockRejectedValue(refused);
    await expect(edit.createPivot!({} as never, "1:2")).rejects.toEqual(refused);
    invoke.mockRejectedValue({ kind: "invalid", code: "no_link_target", message: "english words", currentVersion: null });
    await expect(edit.editNote!("Data", 1, 2, { kind: "removeLink" }, "1:2")).rejects.toMatchObject({ message: t("error_no_link_target") });
  });

  it("checks the numbers and saves the calculated ones", async () => {
    invoke.mockResolvedValue({});
    await edit.numberCheck!();
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|check_numbers", { id: "f1" });
    await edit.acceptRecalculated!(["Data!B2"], "1:2");
    expect(invoke).toHaveBeenLastCalledWith("plugin:amba-office-tauri|accept_numbers", { id: "f1", cells: ["Data!B2"], base: "1:2" });
  });

  it("sorts, filters, replaces, checks and changes tables and pivots in .xlsx and .xlsm only", () => {
    const of = (format: string) => editTransport({ file: { id: "f1", format }, locale: () => "vi" });
    const replaces = ["replaceFind", "replace"] as const;
    const calls = ["planSort", "sort", "readFilters", "readFilterValues", "filter", "numberCheck", "acceptRecalculated", "addTableRow", "createTable", "deleteTableColumns", "resizeTable", "listPivots", "pivotPanel", "createPivot", "editPivot", "refreshPivot"] as const;
    for (const format of ["xls", "xlsb", "csv", "tsv"]) for (const call of calls) expect(of(format)[call], format).toBeUndefined();
    for (const format of ["xls", "xlsb"]) for (const call of replaces) expect(of(format)[call], format).toBeUndefined();
    for (const call of [...calls, ...replaces]) expect(of("xlsm")[call]).toBeTypeOf("function");
    // A text file holds values, rows and columns.
    const kept = ["changeSheets", "changeStructure", "clearContents", "convertText", "paste", "previewSheetDelete", "readSelectionStats", "replace", "replaceFind", "revertOwnerEdit", "sheetTabs", "writeCells"];
    for (const format of ["csv", "tsv"]) expect(Object.keys(of(format)).sort()).toEqual(kept);
    expect(of("xlsx").convertText).toBeUndefined();
  });
});
