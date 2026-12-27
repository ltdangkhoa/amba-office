// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import { A1, answer, close, dialog, error, file, NUMBERS, open, rust, sheetT, t, tauri, wait, type Editor } from "./shellPort.testkit";

describe("the format bar", () => {
  const FORMAT = { fontName: "Arial", fontSize: 11, bold: false, italic: false, underline: false, strike: false, fontColor: null, fill: null, hAlign: "general", vAlign: "bottom", wrap: false, numFormat: "General", numberKind: "general", merged: null, cellStyle: null, styles: [] };
  /** Answers formats, and keeps what was written. */
  function formats(write: () => Promise<unknown> = async () => {}) {
    const sent: { areas: object[]; action: { kind: string } }[] = [];
    rust((cmd, args) => {
      if (cmd === "studio_cell_format") return Promise.resolve(FORMAT);
      if (cmd !== "studio_format") return undefined;
      sent.push(args as (typeof sent)[number]);
      return write().then(() => ({ fileVersion: "v1", revisionId: `r${sent.length}`, cleared: 0 }));
    });
    return sent;
  }

  it("writes a key's format as one step to undo", async () => {
    const sent = formats();
    const e = await open();
    e.shell.sel.selectRect({ ...A1, lastRow: 2 });
    e.grid.dispatchEvent(new KeyboardEvent("keydown", { key: "b", metaKey: true, bubbles: true, cancelable: true }));
    await wait();
    expect(sent).toMatchObject([{ areas: [{ ...A1, lastRow: 2 }], action: { kind: "style", style: { bold: true } } }]);
    expect(e.shell.editor.undoStack.value).toHaveLength(1);
  });

  it("has underline in the cell menu too, as it has bold and italic", async () => {
    const sent = formats();
    const e = await open();
    const entry = e.tools.menuItems!().find((i) => i.id === "fmt-underline")!;
    expect(entry).toMatchObject({ label: sheetT("fmt_underline"), checked: false });
    entry.run!();
    await wait();
    expect(sent.map((s) => s.action)).toEqual([{ kind: "style", style: { underline: true } }]);
  });

  it("says why it does nothing while a write runs, and stays usable", async () => {
    const sent = formats(() => wait(60) as Promise<void>);
    const e = await open();
    e.bar.run("bold");
    await wait(10);
    expect(e.bar.disabled.value).toBe(false);
    for (const [id, value] of [["italic"], ["painter"], ["number", "custom"], ["sort", "asc"], ["filter"]]) {
      e.shell.notice.value = null;
      e.bar.run(id, value);
      expect(e.shell.notice.value, id).toContain(sheetT("canvas_edit_busy_notice"));
    }
    expect(e.bar.format.painter.value).toBeNull();
    expect(e.bar.format.customCode.value).toBeNull();
    await wait(100);
    expect(sent).toHaveLength(1);
  });

  it("lets the painter go when another file comes to the front", async () => {
    const sent = formats();
    const e = await open();
    e.bar.run("painter");
    expect(e.bar.format.painter.value).not.toBeNull();
    // A press on another tab ends before its click shows the file.
    window.dispatchEvent(new Event("pointerup"));
    e.bar.letGo();
    await wait();
    expect(e.bar.format.painter.value).toBeNull();
    expect(sent).toHaveLength(0);
  });

  it("shows the zoom alone for a file that is not edited", async () => {
    formats();
    const e = await open(file({ format: "csv", readOnly: "format" }));
    expect(e.bar.controls.value.map((c) => c.id)).toEqual(["zoom"]);
  });
});

describe("find and replace", () => {
  it("opens under the find box, searches with its options, and is one step to undo", async () => {
    const sent: object[] = [];
    rust((cmd, args) => {
      if (cmd === "studio_replace_find" || cmd === "studio_replace") sent.push(args);
      return cmd === "studio_replace" ? Promise.resolve({ fileVersion: "v1", revisionId: "r1", replaced: 2, skipped: 0, capped: false, recalculated: 0 }) : undefined;
    });
    const e = await open();
    e.grid.dispatchEvent(new KeyboardEvent("keydown", { key: "h", ctrlKey: true, bubbles: true, cancelable: true }));
    await wait();
    expect([e.replace.open.value, e.shell.find.shown.value]).toEqual([true, true]);
    e.shell.find.query.value = "old";
    e.replace.matchCase.value = true;
    e.replace.replacement.value = "new";
    await wait(400);
    const options = { matchCase: true, entireCell: false, lookIn: "formulas", within: "sheet" };
    expect(sent.at(-1)).toMatchObject({ sheet: "Jan", find: "old", options });
    await e.replace.replaceAll();
    expect(sent.find((s) => "replace" in s)).toMatchObject({ sheet: "Jan", replace: { find: "old", with: "new", options, cell: null }, base: "v1" });
    expect(e.shell.editor.undoStack.value).toHaveLength(1);
    e.shell.find.close();
    expect(e.replace.open.value).toBe(false);
  });

  it("keeps no step when no cell changed, and is not offered where it cannot write", async () => {
    rust((cmd) => (cmd === "studio_replace" ? Promise.resolve({ fileVersion: "v1", revisionId: null, replaced: 0, skipped: 0, capped: false, recalculated: 0 }) : undefined));
    const e = await open();
    e.shell.find.query.value = "gone";
    await e.replace.replaceAll();
    expect(e.replace.status.value).toBe(sheetT("canvas_replace_none"));
    expect(e.shell.editor.undoStack.value).toHaveLength(0);
    close();
    const old = await open(file({ format: "xls" }));
    old.replace.show();
    expect(old.replace.open.value).toBe(false);
  });
});

describe("tables", () => {
  const TABLE = { name: "Stock", range: { ...A1, lastRow: 3, lastCol: 2 }, headerRows: 1, totalsRows: 0, styleOptions: { bandedRows: true } };
  /** A sheet with the table `Stock` in A1:C4. `write` answers a change of it. */
  function sheet(write: (change: { kind: string; allowRefErrors?: boolean }) => Promise<unknown> = async () => {}) {
    const sent: { table: string; change: { kind: string } }[] = [];
    const state = rust((cmd, args) => {
      if (cmd === "studio_layout")
        return Promise.resolve({ lastRow: 9, lastCol: 9, defaultRowHeight: 15, defaultColWidth: 9, rowsHiddenByDefault: false, rows: [], cols: [], frozen: null, showGridLines: true, merges: [], tables: [TABLE], sheetIndex: 0, fileVersion: `v${state.version}` });
      if (cmd !== "studio_change_table") return undefined;
      const call = args as (typeof sent)[number];
      sent.push(call);
      return write(call.change).then(() => ({ fileVersion: `v${++state.version}`, revisionId: `r${sent.length}`, recalculated: 0 }));
    });
    return { sent, state };
  }
  const items = (e: Editor) => e.tools.menuItems!();
  const item = (e: Editor, id: string) => items(e).flatMap((i) => [i, ...(i.children ?? [])]).find((i) => i.id === id)!;

  it("grow by a value typed below them, as a step of its own", async () => {
    const { sent, state } = sheet();
    const e = await open();
    e.shell.sel.select(4, 0);
    void e.type("ink");
    expect(await e.typing.finish()).toBe(true);
    expect(state.writes).toEqual(["4,0=ink"]);
    expect(sent).toMatchObject([{ table: "Stock", change: { kind: "expand", row: 4, col: 0 } }]);
    expect(e.shell.editor.undoStack.value).toHaveLength(2);
  });

  it("a table that cannot grow while its file closes keeps the file open; the typed text is saved", async () => {
    const { state } = sheet(() => Promise.reject(error("write")));
    const e = await open();
    e.shell.sel.select(4, 0);
    void e.type("ink");
    expect(await e.typing.finish()).toBe(false);
    expect(state.writes).toEqual(["4,0=ink"]);
    expect(e.shell.notice.value).toContain(t("error_write"));
    expect(e.shell.editor.undoStack.value).toHaveLength(1);
    expect(await e.typing.finish()).toBe(true);
  });

  it("have their entries in the cell menu, each one step to undo", async () => {
    const { sent } = sheet();
    const e = await open();
    e.shell.sel.select(1, 1);
    const ids = items(e).map((i) => i.id);
    expect(ids).toEqual(expect.arrayContaining(["table-rows-above", "table-cols-delete", "table-design-menu"]));
    item(e, "table-rows-below").run!();
    await wait();
    item(e, "table-opt-banded-rows").run!();
    await wait();
    expect(sent.map((s) => s.change)).toEqual([
      { kind: "insertRows", row: 1, col: 1, count: 1, below: true },
      { kind: "options", options: { bandedRows: false } },
    ]);
    expect(e.shell.editor.undoStack.value).toHaveLength(2);
    e.shell.sel.select(8, 8);
    expect(items(e).map((i) => i.id).filter((id) => id.startsWith("table"))).toEqual(["table-create"]);
  });

  it("ask before formulas lose a column they name", async () => {
    const { sent } = sheet(async (c) => {
      if (!c.allowRefErrors) throw { ...error("edit", "invalid"), message: "ops[0]: 1 formula would become #REF!" };
    });
    const e = await open();
    e.shell.sel.select(1, 1);
    item(e, "table-cols-delete").run!();
    await wait();
    expect(dialog()?.textContent).toContain(sheetT("canvas_table_cols_ref_title"));
    await answer("cancel");
    expect(sent).toHaveLength(1);
    item(e, "table-cols-delete").run!();
    await wait();
    await answer("confirm");
    await wait();
    expect(sent.at(-1)!.change).toMatchObject({ kind: "deleteColumns", allowRefErrors: true });
    expect(e.shell.editor.undoStack.value).toHaveLength(1);
  });

  it("say that a typed text is still being written, and are greyed out on an old file", async () => {
    const { sent, state } = sheet();
    const e = await open();
    state.write = () => wait(40) as Promise<void>;
    e.shell.sel.select(1, 1);
    const entry = item(e, "table-rows-below");
    void e.type("7");
    await wait(5);
    entry.run!();
    expect(e.shell.notice.value).toContain(sheetT("canvas_edit_busy_notice"));
    expect(await e.typing.finish()).toBe(true);
    expect(sent).toEqual([]);
    close();
    const old = await open(file({ format: "xls" }));
    old.shell.sel.select(1, 1);
    for (const id of ["table-rows-below", "table-opt-banded-rows"]) expect(item(old, id), id).toMatchObject({ disabled: true, hint: expect.stringContaining(".xls") });
  });
});

describe("the number check", () => {
  it("walks the cells that differ, saves one, and checks again", async () => {
    let found = NUMBERS;
    const sent: object[] = [];
    rust((cmd, args) => {
      if (cmd === "studio_check_numbers") return Promise.resolve(found);
      if (cmd !== "studio_accept_numbers") return undefined;
      sent.push(args);
      return Promise.resolve({ fileVersion: "v1", revisionId: "r1", recalculated: 1 });
    });
    const e = await open();
    await e.numberCheck.run();
    expect([e.numberCheck.open.value, e.numberCheck.count.value]).toEqual([true, 1]);
    await e.numberCheck.next();
    expect(e.shell.sel.active.value).toMatchObject({ row: 1, col: 1 });
    await e.numberCheck.accept("current");
    expect(sent).toEqual([{ id: "f1", cells: ["Jan!B2"], base: "v1" }]);
    expect(e.shell.editor.undoStack.value).toHaveLength(1);
    found = { ...NUMBERS, diffs: [], diffTotal: 0 };
    await e.numberCheck.run();
    expect(e.numberCheck.count.value).toBe(0);
  });

  it("is offered for newer workbooks only, and says why it failed", async () => {
    rust((cmd) => (cmd === "studio_check_numbers" ? Promise.reject(error("read")) : undefined));
    const e = await open();
    await e.numberCheck.run();
    expect(e.numberCheck.open.value).toBe(false);
    expect(e.shell.notice.value).toContain(t("error_read"));
    close();
    for (const over of [{ format: "xls", name: "a.xls" }, { format: "csv", name: "a.csv", readOnly: "format" }] as const) {
      expect((await open(file(over))).numberCheck.checkable(), over.format).toBe(false);
      close();
    }
  });
});

describe("sort and filter", () => {
  const DATA = { ...A1, lastRow: 4, lastCol: 2 };
  /** One filter over `DATA` once it is on; answers plans and keeps what was written. */
  function sheet(write: () => Promise<unknown> = async () => {}) {
    const sent: [string, object][] = [];
    let on = false;
    const state = rust((cmd, args) => {
      if (cmd === "studio_sort_plan") return wait(20).then(() => ({ range: DATA, header: true, headers: ["a", "b", "c"] }));
      if (cmd === "studio_filters") return Promise.resolve({ sheet: on ? { range: DATA, columns: [] } : null, tables: [] });
      if (cmd === "studio_filter_values") return Promise.resolve({ items: ["x", "y"], blank: false, truncated: false, kind: "text" });
      if (cmd !== "studio_sort" && cmd !== "studio_filter") return undefined;
      sent.push([cmd, args]);
      return write().then(() => {
        if (cmd === "studio_filter") on = (args as { action: { kind: string } }).action.kind !== "off";
        return { fileVersion: `v${++state.version}`, revisionId: `r${sent.length}`, recalculated: 0 };
      });
    });
    return sent;
  }
  const items = (e: Editor) => e.tools.menuItems!().map((i) => i.id);

  it("are in the cell menu, after clearing and tables and before the frozen panes, and in the bar before the styles", async () => {
    sheet();
    const e = await open();
    const ids = items(e);
    expect(ids.slice(ids.indexOf("clear-contents"), ids.findIndex((id) => id.startsWith("freeze")))).toEqual(["clear-contents", "comment", "link", "table-create", "sort-asc", "sort-desc", "sort-custom", "filter-toggle"]);
    const bar = e.bar.controls.value.map((c) => c.id);
    expect(bar.slice(bar.indexOf("sep-sort"), bar.indexOf("sep-styles") + 1)).toEqual(["sep-sort", "sort", "filter", "sep-styles"]);
  });

  it("are not offered for a format that cannot be sorted", async () => {
    sheet();
    for (const over of [{ format: "xls" }, { format: "csv", readOnly: "format" }] as const) {
      const e = await open(file(over));
      expect(items(e).filter((id) => /sort|filter/.test(id))).toEqual([]);
      expect(e.bar.controls.value.map((c) => c.id)).not.toContain("sep-sort");
      close();
    }
  });

  it("closing waits for a quick sort that is still being planned", async () => {
    const sent = sheet(() => wait(20) as Promise<void>);
    const e = await open();
    e.bar.run("sort", "desc");
    await wait(5);
    expect(sent).toEqual([]);
    expect(await e.typing.finish()).toBe(true);
    expect(sent).toMatchObject([["studio_sort", { sheet: "Jan", sort: { range: DATA, keyCol: 0, descending: true, header: true }, base: "v1" }]]);
    expect(e.shell.editor.undoStack.value).toHaveLength(1);
  });

  it("does not sort over a typed text that is still to be written: it says so", async () => {
    const sent = sheet();
    const e = await open();
    const answers = tauri.invoke.getMockImplementation()!;
    tauri.invoke.mockImplementation(async (c: string, args: object) => (c === "studio_edit_cells" && (await wait(40)), answers(c, args)));
    void e.type("12");
    await wait(5);
    for (const press of [() => e.filter.toggle(), () => e.bar.run("sort", "asc"), () => e.tools.menuItems!().find((i) => i.id === "sort-asc")!.run!()]) {
      e.shell.notice.value = null;
      await press();
      expect(e.shell.notice.value).toContain(sheetT("canvas_edit_busy_notice"));
    }
    expect(await e.typing.finish()).toBe(true);
    expect(sent).toEqual([]);
  });

  it("⇧⌘L turns the filter on and off, a press on the grid closes its list", async () => {
    const sent = sheet();
    const e = await open();
    const key = () => e.grid.dispatchEvent(new KeyboardEvent("keydown", { key: "L", metaKey: true, shiftKey: true, bubbles: true, cancelable: true }));
    key();
    await wait(60);
    expect(sent.map(([, args]) => (args as { action: object }).action)).toMatchObject([{ kind: "on", row: 0, col: 0 }]);
    expect(e.filter.state.value).toMatchObject({ range: DATA });
    await e.filter.openFor(e.filter.buttons.value[0] ?? { col: 0, key: "0", box: { left: 0, top: 0, width: 10, height: 10 }, filtered: false });
    expect(e.filter.popover.value).not.toBeNull();
    e.tools.pointer!.beforeDown!();
    expect(e.filter.popover.value).toBeNull();
    key();
    await wait(60);
    expect(sent.at(-1)![1]).toMatchObject({ action: { kind: "off" } });
    expect(e.shell.editor.undoStack.value).toHaveLength(2);
  });
});
