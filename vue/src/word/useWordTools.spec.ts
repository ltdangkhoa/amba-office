// Which command of the Word toolbar is in which tab, and what each one does.
import { describe, expect, it, vi } from "vitest";
import { ref } from "vue";
import type { FormatControl } from "../format-bar";
import { tableControls, wordControls } from "./wordFormatAdapter";
import { menuState } from "./tableTarget";
import { useWordTools, type WordToolsOptions } from "./useWordTools";

const t = (k: string) => k;
const btn = (id: string): FormatControl => ({ kind: "button", id, icon: "mdi:x", label: id });

function tools(over: { locked?: boolean; busy?: boolean; inTable?: boolean; changes?: boolean; typingOn?: boolean; pdf?: { exporting: boolean } } = {}) {
  const on = { typingOn: over.typingOn ?? true, zoomElsewhere: false };
  const o = {
    editor: { undo: vi.fn(), redo: vi.fn() },
    typing: { undo: vi.fn(), redo: vi.fn(), canUndo: ref(true), canRedo: ref(true), composition: ref("") },
    typingOn: () => on.typingOn,
    fmt: { visible: ref(!over.locked), disabled: ref(!!over.busy), controls: ref(wordControls(null, t as never, "⌘")), run: vi.fn() },
    table: { shown: ref(!!over.inTable), controls: ref(tableControls(menuState(null), t as never, true)), run: vi.fn() },
    page: { controls: ref(["pageSetup", "headerFooter", "titlePage", "pageNumber", "insertToc"].map(btn)), run: vi.fn() },
    image: { controls: ref([btn("insertImage")]), run: vi.fn((id: string) => id === "insertImage") },
    notes: { insert: vi.fn() },
    comments: { threads: ref([{}]), shown: ref(true), toggle: vi.fn(), startAdd: vi.fn() },
    review: { hasChanges: ref(!!over.changes), paneOpen: ref(false) },
    t,
    sidebarOpen: () => false,
    toggleSidebar: vi.fn(),
    openFind: vi.fn(),
    zoomElsewhere: () => on.zoomElsewhere,
    pdf: () => over.pdf ?? null,
    exportPdf: vi.fn(),
  };
  return { o, on, ...useWordTools(o as unknown as WordToolsOptions) };
}
const seen = (tabs: ReturnType<typeof tools>["tabs"]) => tabs.value.map((x) => [x.id, ...x.controls.map((c) => (c.kind === "separator" ? "|" : c.id))].join(" "));

describe("the tabs of the Word toolbar", () => {
  it("has every command in its tab", () => {
    expect(seen(tools({ inTable: true, changes: true }).tabs)).toEqual([
      "home undo redo | font size | bold italic underline strike fontColor fill | align bullets numbering numberKind indentLess indentMore spacing | style",
      "insert insertTable insertImage | pageBreak insertToc | footnote endnote | comment",
      "page pageSetup headerFooter | titlePage pageNumber",
      "view pages | markup changes comments | zoom",
      "table tableRowAbove tableRowBelow tableColLeft tableColRight | tableRowDelete tableColDelete | tableMerge tableSplit | tableShade table",
    ]);
  });

  it("has only what looks at the pages on a file that cannot be edited, and the table's tab only in a table", () => {
    expect(seen(tools({ locked: true, inTable: true }).tabs)).toEqual(["view pages | comments | zoom"]);
    expect(seen(tools().tabs).map((x) => x.split(" ")[0])).toEqual(["home", "insert", "page", "view"]);
  });

  it("has the PDF in the view tab of a host that saves one, also on a file that cannot be edited", () => {
    const { o, tabs, run } = tools({ locked: true, busy: true, pdf: { exporting: false } });
    expect(seen(tabs)).toEqual(["view pages | comments | zoom | exportPdf"]);
    const button = (all: typeof tabs) => all.value[0].controls.find((c) => c.kind !== "separator" && c.id === "exportPdf") as { disabled?: boolean };
    expect(button(tabs).disabled).toBe(false);
    run("exportPdf");
    expect(o.exportPdf).toHaveBeenCalledOnce();
    expect(button(tools({ locked: true, pdf: { exporting: true } }).tabs).disabled).toBe(true);
  });

  it("while another writer has the file only undo, redo, view and find can be pressed", () => {
    const { tabs, end } = tools({ busy: true });
    const free = tabs.value.flatMap((x) => x.controls).filter((c) => c.kind !== "separator" && !c.disabled);
    expect(free.map((c) => c.id)).toEqual(["undo", "redo", "pages", "comments", "zoom"]);
    expect(end.value.map((c) => [c.id, !!c.disabled])).toEqual([["find", false]]);
  });

  it("undo and redo do what the keys do: with what is typed while keys go to the pages, and not in a composed syllable", () => {
    const { o, on, run } = tools();
    run("undo");
    run("redo");
    expect([o.typing.undo, o.typing.redo, o.editor.undo].map((f) => f.mock.calls.length)).toEqual([1, 1, 0]);
    o.typing.composition.value = "ê";
    run("undo");
    expect(o.typing.undo).toHaveBeenCalledOnce();
    on.typingOn = false;
    run("undo");
    expect(o.editor.undo).toHaveBeenCalledOnce();
  });

  it("undo and redo are grey while there is nothing for them", () => {
    const { o, tabs } = tools();
    const off = () => tabs.value[0].controls.filter((c) => c.kind !== "separator" && c.disabled).map((c) => c.id).filter((id) => /do$/.test(id));
    expect(off()).toEqual([]);
    o.typing.canUndo.value = o.typing.canRedo.value = false;
    expect(off()).toEqual(["undo", "redo"]);
  });

  it("sends each command where it is done", () => {
    const { o, run } = tools();
    run("bold");
    run("insertTable", "2x3");
    run("tableRowDelete");
    run("headerFooter", "footer");
    run("insertImage");
    run("footnote");
    run("comment");
    run("changes");
    run("find");
    expect(o.fmt.run.mock.calls).toEqual([["bold", undefined]]);
    expect(o.table.run.mock.calls).toEqual([["insertTable", "2x3"], ["table", "rowDelete"]]);
    expect(o.page.run.mock.calls).toEqual([["headerFooter", "footer"]]);
    expect(o.notes.insert.mock.calls).toEqual([["footnote"]]);
    expect([o.comments.startAdd.mock.calls.length, o.openFind.mock.calls.length, o.review.paneOpen.value]).toEqual([1, 1, true]);
  });
});
