// A write that lands, or is undone or redone, on another sheet than the one shown says which: the
// view stays where it is. On the sheet shown the notices are as they were.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { defineComponent, h, nextTick } from "vue";
import SheetEditor from "./SheetEditor.vue";
import { memoryShell, recordingContext } from "./sheetPort.testkit";
import { sheetText, useSheetNotice } from ".";
import { useSheetShell, type SheetShell } from "./useSheetShell";

let w: VueWrapper | null = null;

beforeEach(() => {
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => (queueMicrotask(() => cb(0)), 1));
  vi.stubGlobal("cancelAnimationFrame", () => {});
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(800);
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(600);
});
afterEach(() => {
  w?.unmount();
  w = null;
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function settle() {
  for (let i = 0; i < 8; i++) {
    await flushPromises();
    await nextTick();
  }
}

/** A workbook of two sheets, the first shown; `write` is one of the editor's own steps on a sheet. */
async function open(first = "Jan") {
  const sheets = [
    { name: first, cells: [{ row: 0, col: 0, value: "Item" }] },
    { name: "Feb", cells: [{ row: 0, col: 0, value: "Plum" }] },
  ];
  const { host } = memoryShell(sheets, { text: (key, params) => sheetText(key, params) });
  let shell!: SheetShell;
  w = mount(
    defineComponent({
      setup() {
        const context = () => Object.assign(recordingContext().ctx, { canvas: { width: 800, height: 600 } }) as never;
        shell = useSheetShell({ host, sheets: () => sheets.map((s) => ({ name: s.name })), emptySheet: (name) => ({ name }), showFormulas: () => undefined, context });
        shell.attach();
        return () => h(SheetEditor, { shell });
      },
    }),
    { attachTo: document.body },
  );
  await settle();
  const notice = () => w!.find('[data-testid="canvas-notice"]');
  return {
    shell,
    notice,
    shown: () => (notice().exists() ? notice().text() : null),
    show: async (i: number) => {
      shell.activeSheetIndex.value = i;
      await settle();
    },
    write: async (sheet: string, say?: string, wide?: boolean) => {
      if (say) shell.showNotice(say);
      shell.editor.record({ sheet, cells: [], ...(wide ? { wide } : {}), replay: async () => true });
      await settle();
    },
  };
}

describe("a write on another sheet than the one shown", () => {
  it("adds the sheet to the notice of the write, before or after it", async () => {
    const t = await open();
    await t.show(1);
    await t.write("Jan", "Sorted 3 rows");
    expect(t.shown()).toBe("Sorted 3 rows · on sheet Jan");
    t.shell.editor.record({ sheet: "Jan", cells: [], replay: async () => true });
    t.shell.showNotice("Tidied");
    await settle();
    expect(t.shown()).toBe("Tidied · on sheet Jan");
    expect(t.shell.activeSheetIndex.value).toBe(1);
  });

  it("its undo and its redo say so too, and the view stays", async () => {
    const t = await open();
    await t.write("Jan");
    await t.show(1);
    await t.shell.editor.undo();
    await settle();
    expect(t.shown()).toBe("Undone · on sheet Jan");
    await t.shell.editor.redo();
    await settle();
    expect(t.shown()).toBe("Redone · on sheet Jan");
    expect(t.shell.activeSheetIndex.value).toBe(1);
  });

  it("a typed cell undone from another sheet", async () => {
    const t = await open();
    t.shell.editor.open("7");
    await t.shell.editor.commit("down");
    await settle();
    expect(t.shown()).toBeNull();
    await t.show(1);
    await t.shell.editor.undo();
    await settle();
    expect(t.shown()).toBe("Undone · on sheet Jan");
  });

  it("without a notice of its own (a new table) it is said alone, with a capital letter", async () => {
    const t = await open();
    await t.show(1);
    await t.write("Jan");
    expect(t.shown()).toBe("On sheet Jan");
  });

  it("on the sheet shown, and for a step of the whole workbook, the notices are as before", async () => {
    const t = await open();
    await t.write("Jan", "Sorted 3 rows");
    expect([t.shown(), t.notice().classes()]).toEqual(["Sorted 3 rows", ["canvas-notice"]]);
    await t.shell.editor.undo();
    await settle();
    expect(t.shown()).toBe("Undone");
    await t.show(1);
    await t.write("Jan", "Sheet renamed", true);
    expect(t.shown()).toBe("Sheet renamed");
    await t.shell.editor.undo();
    await settle();
    expect(t.shown()).toBe("Undone");
  });

  it("the name is text: quotes, a tag and what looks like a placeholder", async () => {
    const name = `"A" <b>x</b> $& {name}'s`;
    const t = await open(name);
    await t.show(1);
    await t.write(name, "Sorted 3 rows");
    expect(t.shown()).toBe(`Sorted 3 rows · on sheet ${name}`);
    expect(t.notice().find("b").exists()).toBe(false);
  });

  // The cut itself is CSS (no wrap, an ellipsis), which this environment does not lay out.
  it("a line with a name is marked to stay one line; an error may wrap", async () => {
    const t = await open("x".repeat(31));
    await t.show(1);
    await t.write("x".repeat(31), "Sorted 3 rows");
    expect(t.notice().classes()).toEqual(["canvas-notice", "one-line"]);
    t.shell.showNotice("Not saved: a long reason", "warn");
    await settle();
    expect(t.notice().classes()).toEqual(["canvas-notice", "warn"]);
  });
});

describe("the sheet's name in the notice line", () => {
  const flush = () => Promise.resolve();

  it("the first letter is the locale's capital, the name keeps its own", async () => {
    const tr = useSheetNotice({ locale: () => "tr" });
    tr.noteSheet("ice sheet i");
    await flush();
    expect(tr.notice.value).toBe("İce sheet i");
    const name = useSheetNotice({ locale: () => "vi" });
    name.noteSheet("trên sheet doanh thu");
    await flush();
    expect(name.notice.value).toBe("Trên sheet doanh thu");
  });

  it("alone it does not cover an error, and it is added to no later notice", async () => {
    const n = useSheetNotice();
    n.showNotice("Not saved", "warn");
    await flush();
    n.noteSheet("on sheet Jan");
    await flush();
    expect(n.notice.value).toBe("Not saved");
    n.showNotice("Copied 3 cells");
    expect(n.notice.value).toBe("Copied 3 cells");
  });

  it("two steps of one command name the sheet once", async () => {
    const n = useSheetNotice();
    n.showNotice("Pasted 3 cells");
    n.noteSheet("on sheet Jan");
    n.noteSheet("on sheet Jan");
    await flush();
    expect(n.notice.value).toBe("Pasted 3 cells · on sheet Jan");
  });
});
