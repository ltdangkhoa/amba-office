// @vitest-environment jsdom
import { SHEET_COLS, SHEET_ROWS } from "amba-office-render";
import { describe, expect, it, vi } from "vitest";
import type { OpenFile } from "./openFile";
import { A1, activeId, answer, canCloseAll, closeFile, copyAsXlsx, dialog, editorText, error, file, files, notice, onFinish, open, pasted, PORT, READS, rust, sheetT, shellPort, t, tauri, wait, type Editor } from "./shellPort.testkit";

const CELL = { row: 1, col: 0, value: 1, style: 0 };
/** The right edge of column A. */
const COLUMN = { axis: "col", index: 0, start: 40, size: 64 } as const;
/** The other kinds of write, with the command each one sends. */
const WRITES: [string, (e: Editor) => unknown][] = [
  ["plugin:amba-office-tauri|fill", (e) => e.shell.fill.fill(A1, { ...A1, lastRow: 3 }, false)],
  ["plugin:amba-office-tauri|change_lines", (e) => e.structure.run({ axis: "rows", at: 0, count: 1, action: "insert" })],
  ["plugin:amba-office-tauri|shift_cells", (e) => {
    e.structure.handleKey(new KeyboardEvent("keydown", { key: "-", metaKey: true }));
    return e.structure.confirm();
  }],
  ["plugin:amba-office-tauri|clear", (e) => {
    e.shell.sel.selectRect({ ...A1, lastRow: 2 });
    return e.cells.clearContents();
  }],
  ["plugin:amba-office-tauri|edit_note", (e) => {
    e.cells.openComment();
    return e.cells.saveComment("why");
  }],
  ["plugin:amba-office-tauri|refresh_pivot", (e) => e.pivots.pivot.refresh(null)],
  ["plugin:amba-office-tauri|change_sheets", (e) => e.shell.tabs.rename("Jan", "June")],
  ["plugin:amba-office-tauri|format", (e) => e.bar.run("bold")],
  ["plugin:amba-office-tauri|resize", (e) => e.resize.resizeTo(COLUMN, 100)],
  ["plugin:amba-office-tauri|default_size", (e) => {
    e.shell.sel.selectRect({ ...A1, lastRow: SHEET_ROWS - 1, lastCol: SHEET_COLS - 1 });
    return e.resize.resizeTo(COLUMN, 100);
  }],
  ["plugin:amba-office-tauri|freeze", (e) => e.freeze.freezeFirstRow()],
  ["plugin:amba-office-tauri|hide_lines", (e) => e.hideLines.run({ axis: "rows", at: 1, count: 1, hidden: true })],
  ["plugin:amba-office-tauri|number_text", (e) => e.numberText.run("convert", [A1])],
  ["plugin:amba-office-tauri|edit_cond_formats", (e) => e.condFormat.runBar("condFormat", "clear:sheet")],
  ["plugin:amba-office-tauri|set_validation", async (e) => {
    await e.dataValidation.show();
    return e.dataValidation.dialog.save("A1", null);
  }],
  ["plugin:amba-office-tauri|add_chart", (e) => e.drawings.chart.runBar("insertChart", "column")],
  ["plugin:amba-office-tauri|edit_name", (e) => e.names.dialog.change({ change: "delete", name: "Rate", sheet: null })],
  ["plugin:amba-office-tauri|sort", (e) => e.sort.run({ range: { ...A1, lastRow: 3 }, keyCol: 0, descending: false, header: true })],
  ["plugin:amba-office-tauri|filter", (e) => e.filter.toggle()],
  ["plugin:amba-office-tauri|replace", (e) => {
    e.shell.find.query.value = "old";
    return e.replace.replaceAll();
  }],
  ["plugin:amba-office-tauri|change_table", (e) => e.shell.editor.tables.design.create({ ...A1, lastRow: 3 }, true)],
  ["plugin:amba-office-tauri|accept_numbers", async (e) => {
    if (!e.numberCheck.open.value) await e.numberCheck.run();
    return e.numberCheck.accept("all");
  }],
  ["plugin:amba-office-tauri|paste", (e) => e.shell.paste.onPaste(pasted("7"))],
];

/** The calls that change the file. A new call goes here or into `READS`: whoever adds it says which it is. */
const CHANGES = [
  "writeCells", "revertOwnerEdit", "paste", "fill", "putCells", "changeStructure", "clearContents", "format", "resize", "resizeDefault", "freeze", "hideLines", "numberText", "editCondFormats", "setValidation", "editName", "calculate", "changeSheets", "shiftCells", "sort", "sortLevels", "filter",
  "replace", "acceptRecalculated", "addTableRow", "expandTable", "expandTableRange", "fillTableColumn", "insertTableRows", "deleteTableRows", "insertTableColumns", "deleteTableColumns", "setTableOptions", "createTable", "convertTableToRange", "resizeTable",
  "tidy", "savePageSetup", "exportPdf", "moveDrawing", "deleteDrawing", "setDrawingLink", "editChart", "addChart", "editNote", "createPivot", "editPivot", "refreshPivot",
];

describe("shellPort", () => {
  it("says what each kind of file can do", () => {
    const port = (over: Partial<OpenFile>) => shellPort({ ...PORT, file: file(over) });
    expect(port({}).file.editableFormat()).toBe(true);
    expect(port({}).file.binaryExt()).toBeNull();
    expect(port({ format: "xls" }).file.binaryExt()).toBe(".xls");
    const csv = port({ format: "csv" });
    expect([csv.file.sheetless(), csv.file.editableFormat(), csv.readOnlyFormat()]).toEqual([true, true, false]);
    expect(port({ readOnly: "disk" }).readOnlyFormat()).toBe(true);
    expect(port({}).file.sheetsEditable()).toBe(true);
    expect(csv.file.sheetsEditable()).toBe(false);
  });

  it("names a version once the sheets are read, so that the grid reads again", () => {
    let ready = false;
    const f = file();
    const host = shellPort({ ...PORT, file: f, ready: () => ready });
    const versions = [host.fileVersion()];
    ready = true;
    versions.push(host.fileVersion());
    f.outside = "2:9";
    versions.push(host.fileVersion());
    expect(versions[0]).toBeUndefined();
    expect(new Set(versions).size).toBe(3);
  });

  it("has every call of the transport in one of two groups: it reads, or it changes the file", () => {
    const { edit } = shellPort({ ...PORT, file: file() });
    const calls = Object.keys(edit);
    expect(calls.filter((name) => name in READS === CHANGES.includes(name))).toEqual([]);
    expect(CHANGES.filter((name) => !calls.includes(name))).toEqual([]);
  });

  it("asks for the region of a workbook; the grid reads a text file's cells itself", async () => {
    const around = { firstRow: 0, firstCol: 0, lastRow: 4, lastCol: 2 };
    tauri.invoke.mockResolvedValue(around);
    const port = (over: Partial<OpenFile>) => shellPort({ ...PORT, file: file(over) });
    expect(await port({}).region("Jan", 2, 1)).toEqual(around);
    expect(tauri.invoke.mock.calls).toEqual([["plugin:amba-office-tauri|region", { id: "f1", sheet: "Jan", at: { row: 2, col: 1 } }]]);
    expect(await port({ format: "csv" }).region("x", 2, 1)).toBeNull();
  });

  it("promises an .xlsx copy of an older file, unless the disk protects it", () => {
    const says = (format: string, readOnly: OpenFile["readOnly"], key: Parameters<typeof editorText>[1]) => editorText({ format, readOnly }, key, { ext: `.${format}` });
    expect(says("xls", null, "canvas_xls_save_copy")).toBe("Save a copy as .xlsx");
    expect(says("ods", "format", "canvas_legacy_save_as")).toBe("Save as .xlsx to edit");
    expect(says("ods", "format", "canvas_legacy_tip")).toContain(".ods file");
    for (const [format, readOnly] of [["csv", "disk"], ["xls", "disk"], ["ods", "disk"], ["xlsx", "disk"]] as const) {
      for (const key of ["canvas_legacy_save_as", "canvas_legacy_tip"] as const) expect(says(format, readOnly, key), format).not.toMatch(/\.xlsx/);
    }
    expect(says("xlsx", null, "canvas_copied")).toContain("Copied");
  });
});

/** An older file in the editor; `made` runs when its .xlsx copy is made. */
async function older(made: () => void) {
  const COPY = { id: "f2", name: "Old.xlsx", folder: "Work", format: "xlsx", readOnly: null };
  const state = rust((cmd) => (cmd === "plugin:amba-office-tauri|copy_as_xlsx" ? (made(), Promise.resolve({ file: COPY, macrosDropped: false })) : undefined));
  const old = file({ name: "Old.xls", format: "xls" });
  files.push(old);
  const e = await open(old);
  return { e, state, release: onFinish("f1", e.typing.finish) };
}

describe("useTyping", () => {
  it("writes a typed text once, as one undo step", async () => {
    const state = rust();
    const e = await open();
    await e.type("12");
    await wait();
    expect(state.writes).toEqual(["0,0=12"]);
    expect(e.shell.editor.undoStack.value).toHaveLength(1);
    expect(e.shell.editor.editing.value).toBeNull();
    expect(e.typing.unsaved.value).toBe(false);
  });

  it("keeps a text that was not saved in the bar; back in its cell, Enter saves it", async () => {
    const state = rust();
    const e = await open();
    state.write = async () => Promise.reject(error("write"));
    await e.type("rent");
    await wait();
    // The person has gone on: no cell opens by itself.
    expect(e.shell.editor.editing.value).toBeNull();
    expect(e.shell.kept.shown.value).toMatchObject({ at: "A1", value: "rent", open: false });
    expect(e.shell.notice.value).toContain(t("error_write"));
    await e.shell.kept.back();
    await wait();
    expect(e.shell.editor.editing.value).toMatchObject({ row: 0, col: 0, sheet: "Jan" });
    expect(e.shell.editor.draft.value).toBe("rent");
    expect(e.typing.unsaved.value).toBe(true);
    expect(e.shell.notice.value).toContain(t("error_write"));
    expect(e.shell.notice.value).toContain(t("still_open"));
    state.write = async () => {};
    await e.shell.editor.commit("down");
    await wait();
    expect(state.writes).toEqual(["0,0=rent"]);
    expect(e.typing.unsaved.value).toBe(false);
  });

  it("offers the .xlsx copy for a text the file cannot hold, in the bar and back in its cell", async () => {
    const state = rust();
    const e = await open(file({ format: "xlsb" }));
    state.write = async () => Promise.reject(error("xlsb_shared_formula_unsupported", "invalid"));
    await e.type("5");
    await wait();
    expect(e.shell.kept.shown.value).toMatchObject({ value: "5", open: false });
    expect(e.typing.refusedShown.value).toBe(true);
    await e.shell.kept.back();
    await wait();
    expect(e.shell.editor.draft.value).toBe("5");
    expect(e.shell.notice.value?.split("\n")).toEqual([editorText({ format: "xlsb", readOnly: null }, "canvas_xls_refused"), t("still_open")]);
    expect(e.typing.refusedShown.value).toBe(true);
    state.write = async () => Promise.reject(error("write"));
    await e.shell.editor.commit(null);
    await wait();
    expect(e.shell.notice.value).toContain(t("still_open"));
    expect(e.typing.refusedShown.value).toBe(false);
  });

  it.each(["in the bar", "back in its cell"])("makes the .xlsx copy while such a text waits %s, and keeps the text", async (where) => {
    const { e, state, release } = await older(() => {});
    state.write = async () => Promise.reject(error("xls_edit_unsupported", "invalid"));
    await e.type("5");
    await wait();
    if (where !== "in the bar") await e.shell.kept.back();
    await copyAsXlsx("f1");
    expect(files.map((f) => f.name)).toEqual(["Old.xls", "Old.xlsx"]);
    expect(e.typing.unsaved.value).toBe(true);
    expect(e.shell.kept.shown.value).toMatchObject(where === "in the bar" ? { value: "5", open: false } : { open: true });
    // Closing still stays with it.
    await closeFile("f1");
    expect(files).toHaveLength(2);
    release();
  });

  it("the .xlsx copy takes in a text that is still being typed, while another waits", async () => {
    const made: string[][] = [];
    const { e, state, release } = await older(() => made.push([...state.writes]));
    state.write = async () => Promise.reject(error("xls_edit_unsupported", "invalid"));
    await e.type("5");
    await wait();
    state.write = async () => {};
    e.shell.sel.select(3, 0);
    e.shell.editor.open("7");
    await copyAsXlsx("f1");
    expect(made).toEqual([["3,0=7"]]);
    expect(e.shell.editor.owed().map((k) => k.value)).toEqual(["5"]);
    release();
  });

  it("the .xlsx copy is made at the first click when its own save is what refuses the text", async () => {
    const { e, state, release } = await older(() => {});
    state.write = async () => Promise.reject(error("xls_edit_unsupported", "invalid"));
    e.shell.editor.open("5");
    await copyAsXlsx("f1");
    expect(files.map((f) => f.name)).toEqual(["Old.xls", "Old.xlsx"]);
    expect(e.shell.editor.owed().map((k) => k.value)).toEqual(["5"]);
    release();
  });

  it("makes no .xlsx copy when a save fails for another reason", async () => {
    const { e, state, release } = await older(() => {});
    state.write = async () => Promise.reject(error("write"));
    e.shell.editor.open("5");
    await copyAsXlsx("f1");
    expect(files).toHaveLength(1);
    release();
  });

  it("keeps a text typed on an old version, and saves it on the new one", async () => {
    const state = rust();
    const e = await open();
    state.version = 7;
    await e.type("late");
    await wait();
    // No cell can be read here, so nobody knows where its own is now: the person goes there first.
    expect(state.writes).toEqual([]);
    expect(e.shell.kept.shown.value).toMatchObject({ value: "late", open: false, lost: true });
    await e.shell.kept.back();
    await wait(800);
    await e.shell.editor.commit(null);
    await wait();
    expect(state.writes).toEqual(["0,0=late"]);
  });

  it("stays on the sheet the person went to, and the bar leads back to the text", async () => {
    const state = rust();
    const e = await open();
    state.write = async () => Promise.reject(error("write"));
    e.shell.editor.open("x");
    await wait(5);
    e.shell.activeSheetIndex.value = 1;
    await wait(60);
    expect(e.shell.activeSheetIndex.value).toBe(1);
    await e.shell.kept.back();
    await wait();
    expect(e.shell.activeSheetIndex.value).toBe(0);
    expect(e.shell.editor.draft.value).toBe("x");
  });

  it("types on while a change is written: every commit in order, one undo step each", async () => {
    const state = rust();
    const e = await open();
    state.write = () => wait(40) as Promise<void>;
    void e.type("12");
    e.press("3");
    e.shell.editor.draft.value = "34";
    void e.shell.editor.commit("right");
    e.press("5");
    void e.shell.editor.commit("down");
    expect(await e.typing.finish()).toBe(true);
    expect(state.writes).toEqual(["0,0=12", "1,0=34", "1,1=5"]);
    expect(e.shell.editor.undoStack.value).toHaveLength(3);
  });

  it("keeps every text of a failed run, and leads back to one after the other", async () => {
    const state = rust();
    const e = await open();
    state.write = () => wait(20).then(() => Promise.reject(error("write")));
    void e.type("a");
    void e.type("b");
    await wait(80);
    expect(e.shell.editor.kept.value).toMatchObject([{ row: 0, col: 0, value: "a" }, { row: 1, col: 0, value: "b" }]);
    expect(await e.typing.finish()).toBe(false);
    expect(e.shell.editor.draft.value).toBe("a");
    state.write = async () => {};
    // Closing does not write a text that came back: Enter does.
    expect(await e.typing.finish()).toBe(false);
    expect(state.writes).toEqual([]);
    await e.shell.editor.commit("down");
    await wait();
    await e.shell.kept.back();
    // It can be written once its cell was read.
    await wait();
    await e.shell.editor.commit("down");
    expect(state.writes).toEqual(["0,0=a", "1,0=b"]);
    expect(await e.typing.finish()).toBe(true);
    expect(e.typing.unsaved.value).toBe(false);
  });

  it("a refused text the person left waits: they stay on another sheet, and closing shows it instead", async () => {
    const state = rust();
    const e = await open();
    // Another program wrote the file.
    state.version = 2;
    await e.type("rent");
    await wait();
    expect(e.shell.kept.shown.value).toMatchObject({ at: "A1", value: "rent", open: false });
    e.shell.activeSheetIndex.value = 1;
    await wait();
    expect(e.shell.editor.editing.value).toBeNull();
    // Working there does not lead back either.
    e.shell.editor.open("x");
    e.shell.editor.cancel();
    await wait();
    expect(e.shell.activeSheetIndex.value).toBe(1);
    expect(e.shell.kept.shown.value).toMatchObject({ at: "Jan!A1", value: "rent", open: false });
    expect(e.typing.unsaved.value).toBe(true);
    expect(await e.typing.finish()).toBe(false);
    expect(e.shell.activeSheetIndex.value).toBe(0);
    expect(e.shell.editor.editing.value).toMatchObject({ row: 0, col: 0, sheet: "Jan", kept: true });
    expect(e.shell.editor.draft.value).toBe("rent");
    // Asked again, it still does not close over it, nor write it.
    expect(await e.typing.finish()).toBe(false);
    expect(state.writes).toEqual([]);
    e.shell.editor.cancel();
    expect(await e.typing.finish()).toBe(true);
  });

  it("says that a paste during a write does nothing", async () => {
    const state = rust();
    const e = await open();
    state.write = () => wait(40) as Promise<void>;
    void e.type("12");
    const key = new KeyboardEvent("keydown", { key: "v", metaKey: true, bubbles: true, cancelable: true });
    e.grid.dispatchEvent(key);
    expect(key.defaultPrevented).toBe(true);
    expect(e.shell.notice.value).toBe(editorText({ format: "xlsx", readOnly: null }, "canvas_edit_busy_notice"));
    expect(await e.typing.finish()).toBe(true);
    expect(state.writes).toEqual(["0,0=12"]);
  });

  it("says that another program has the file open, keeps the text, and forgets it after a write", async () => {
    const state = rust();
    const f = file();
    const e = await open(f);
    state.write = async () => {
      throw error("open_elsewhere", "busy");
    };
    await e.type("12");
    await wait();
    expect(e.shell.notice.value).toContain(t("error_open_elsewhere"));
    expect(e.shell.kept.shown.value).toMatchObject({ at: "A1", value: "12", open: false });
    expect([e.shell.editor.readOnly.value, state.writes, e.typing.unsaved.value]).toEqual([true, [], true]);
    // The tip beside "read-only" says it too.
    const tip = () => shellPort({ ...PORT, file: f }).text("canvas_edit_busy_tip");
    expect(tip()).toBe(t("error_open_elsewhere"));
    // Closed there. The studio's own writes read as before again.
    state.write = async () => {};
    await vi.waitFor(() => expect(e.shell.editor.readOnly.value).toBe(false), 6000);
    await e.shell.kept.back();
    await wait();
    await e.shell.editor.commit("down");
    await wait();
    expect([state.writes, e.shell.kept.shown.value, tip()]).toEqual([["0,0=12"], null, sheetT("canvas_edit_busy_tip")]);
  }, 10_000);

  it("closing waits for a width that waits for a typed text", async () => {
    const done: string[] = [];
    const state = rust((command) => {
      if (command !== "plugin:amba-office-tauri|resize") return undefined;
      done.push("width");
      return Promise.resolve({ fileVersion: "v2", revisionId: "r9", cols: [], rows: [] });
    });
    const e = await open();
    state.write = async () => (await wait(40), void done.push("text"));
    void e.type("12");
    await wait(10);
    expect(e.shell.editor.saving.value).toBe(true);
    void e.resize.resizeTo(COLUMN, 100);
    expect(await e.typing.finish()).toBe(true);
    expect(done).toEqual(["text", "width"]);
  });

  it.each(WRITES)("%s: closing waits for it, and a failed one is said and keeps the file open", async (command, write) => {
    rust();
    const answer = tauri.invoke.getMockImplementation()!;
    let fails = false;
    const sent: unknown[] = [];
    tauri.invoke.mockImplementation(async (c: string, args: { base: string }) => {
      if (c !== command) return answer(c, args);
      await wait(30);
      sent.push(args.base);
      if (fails) throw error("write");
      return { fileVersion: "v2", revisionId: "r1", before: [CELL], after: [CELL], recalculated: 0, sheets: [], active: "Jan", area: A1, cells: 1, cols: [], rows: [], replaced: 1, skipped: 0, capped: false };
    });
    const e = await open();
    void write(e);
    expect(await e.typing.finish()).toBe(true);
    expect(sent).toEqual(["v1"]);
    expect(e.shell.editor.undoStack.value).toHaveLength(1);
    await wait();
    fails = true;
    void write(e);
    expect(await e.typing.finish()).toBe(false);
    expect(e.shell.notice.value).toContain(t("error_write"));
    expect(e.shell.editor.undoStack.value).toHaveLength(1);
    expect(await e.typing.finish()).toBe(true);
  });

  it("counts every call that is not a read, also one that nobody named here", async () => {
    rust();
    const e = await open();
    const asked: string[] = [];
    const failing = (name: string) => () => (asked.push(name), Promise.reject(error("write")));
    const names = [...Object.keys(e.shell.host.edit), "aWriteOfLater"];
    const edit = e.typing.watchWrites(Object.fromEntries(names.map((name) => [name, failing(name)])) as never) as unknown as Record<string, () => Promise<unknown>>;
    const kept: string[] = [];
    for (const name of names) {
      const call = edit[name]().catch(() => {});
      if (!(await e.typing.finish())) kept.push(name);
      await call;
    }
    expect(asked).toEqual(names);
    expect(names.filter((name) => !kept.includes(name))).toEqual(names.filter((name) => name in READS));
    expect(kept).toContain("aWriteOfLater");
  });

  it("finish saves the open cell, or says no and keeps it until it is dropped", async () => {
    const state = rust();
    const e = await open();
    e.shell.editor.open("open");
    expect(await e.typing.finish()).toBe(true);
    expect(state.writes).toEqual(["0,0=open"]);
    state.write = async () => Promise.reject(error("write"));
    e.shell.editor.open("again");
    expect(await e.typing.finish()).toBe(false);
    expect(await e.typing.finish()).toBe(false);
    expect(e.shell.editor.draft.value).toBe("again");
    e.shell.editor.cancel();
    expect(await e.typing.finish()).toBe(true);
  });
});

/** A list longer than what is offered: a text that is not in it is checked by the Rust side. */
const LIST = { items: ["Red"], values: ["Red"], truncated: true, allowBlank: true, showErrorMessage: true, errorStyle: "warning", errorTitle: null, error: "Pick a colour" };

describe("closing while a typed text is checked", () => {
  it("a file waits for the check and for the person's answer, then for the write", async () => {
    const state = rust();
    state.rule = LIST;
    state.check = () => wait(40) as Promise<void>;
    const e = await open();
    void e.type("Purple");
    let closed: boolean | undefined;
    void e.typing.finish().then((ok) => (closed = ok));
    await wait(80);
    expect([closed, state.writes, !!dialog()]).toEqual([undefined, [], true]);
    await answer("confirm");
    expect([closed, state.writes]).toEqual([true, ["0,0=Purple"]]);
  });

  it("No goes back to the text and keeps the file open, without asking again", async () => {
    const state = rust();
    state.rule = LIST;
    const e = await open();
    void e.type("Purple");
    const closed = e.typing.finish();
    await wait();
    await answer("no");
    expect(await closed).toBe(false);
    expect([dialog(), e.shell.editor.draft.value, state.writes]).toEqual([null, "Purple", []]);
  });

  it("a window is answered in time: a check that takes long, or a question, keeps it open", async () => {
    const state = rust();
    state.rule = LIST;
    const e = await open();
    e.shell.editor.open("Purple");
    const start = performance.now();
    expect(await e.typing.finish({ since: start })).toBe(false);
    // The app takes a page that says nothing for 3 s for a stuck one.
    expect(performance.now() - start).toBeLessThan(2500);
    expect([!!dialog(), e.shell.editor.draft.value, state.writes]).toEqual([true, "Purple", []]);
    await answer("confirm");
    expect(state.writes).toEqual(["0,0=Purple"]);
    expect(await e.typing.finish({ since: performance.now() })).toBe(true);
  });

  it("a window waits for a write however long it takes", async () => {
    const state = rust();
    const e = await open();
    state.write = () => wait(2300) as Promise<void>;
    void e.type("12");
    expect(await e.typing.finish({ since: performance.now() })).toBe(true);
    expect(state.writes).toEqual(["0,0=12"]);
  });
});

describe("closing", () => {
  it("a tab stays open when its last change was not saved", async () => {
    files.push(file());
    tauri.invoke.mockResolvedValue(undefined);
    let ok = false;
    const release = onFinish("f1", async () => ok);
    await closeFile("f1");
    expect(files).toHaveLength(1);
    expect(notice.value).toEqual({ text: t("stays_open", { name: "Budget.xlsx" }), warn: true });
    ok = true;
    await closeFile("f1");
    expect(files).toHaveLength(0);
    expect(tauri.invoke).toHaveBeenCalledWith("plugin:amba-office-tauri|close", { id: "f1" });
    release();
  });

  it("the window asks every file before it closes", async () => {
    files.push(file(), file({ id: "f2", name: "Plan.xlsx" }));
    let ok = false;
    const release = [onFinish("f1", async () => true), onFinish("f2", async () => ok)];
    expect(await canCloseAll()).toBe(false);
    expect([activeId.value, notice.value]).toEqual(["f2", { text: t("stays_open", { name: "Plan.xlsx" }), warn: true }]);
    ok = true;
    expect(await canCloseAll()).toBe(true);
    release.forEach((r) => r());
  });
});
