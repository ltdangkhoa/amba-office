// @vitest-environment jsdom
// A number copied in the sheet and pasted into it as plain text is the number of its cell, for a person
// whose decimal sign is a comma: `12,345` from elsewhere is a guess (12345), from here it is known.
import { mount, type VueWrapper } from "@vue/test-utils";
import { rememberCopy, type CellRect, type SpreadsheetPasteCell } from "amba-office-render";
import { afterEach, describe, expect, it, vi } from "vitest";
import { defineComponent, h } from "vue";
import SheetEditor from "./SheetEditor.vue";
import { memoryShell, recordingContext } from "./sheetPort.testkit";
import { settle, stubPage } from "./sheetWriters.testkit";
import { useSheetShell, type SheetShell } from "./useSheetShell";

const rect = (r: number, c: number): CellRect => ({ firstRow: r, firstCol: c, lastRow: r, lastCol: c });

let w: VueWrapper | null = null;
stubPage();
afterEach(() => {
  w?.unmount();
  w = null;
  rememberCopy(null);
});

class Item {
  constructor(readonly data: Record<string, string>) {}
}

/** A1 12.345, C1 the same by a formula, E1 a date in words, G1 a text of digits, I1 a formula with a number. */
async function open() {
  const cells = [
    { row: 0, col: 0, value: 12.345, text: "12,345", edit: "12,345" },
    { row: 0, col: 2, value: 12.345, text: "12,35", formula: "A1", edit: "12,345" },
    { row: 0, col: 4, value: 46000, text: "9 thg 12", edit: "09/12/2025" },
    { row: 0, col: 6, value: "12,345" },
    { row: 0, col: 8, value: 1.234, text: "1,234", formula: "A1*1.234" },
  ];
  const memory = memoryShell([{ name: "Jan", cells }], {
    locale: () => "vi",
    ownCopy: { remember: (c) => rememberCopy(c && { ...c, projectId: "", filePath: "book" }), isSameFile: () => true },
  });
  let pasted: SpreadsheetPasteCell[] = [];
  const paste = async (_s: string, list: SpreadsheetPasteCell[]) => ((pasted = list), { fileVersion: "v1", revisionId: null, cells: list.length });
  const host = { ...memory.host, edit: { ...memory.host.edit, paste } };
  let clip = "";
  let rich = "";
  vi.stubGlobal("navigator", { userAgent: "", platform: "", clipboard: { writeText: async (t: string) => void (clip = t), readText: async () => clip, write: async ([i]: Item[]) => void ([clip, rich] = [i.data["text/plain"], i.data["text/html"]]) } });
  vi.stubGlobal("Blob", class { constructor(parts: string[]) { return Object(parts[0]); } });
  vi.stubGlobal("ClipboardItem", Item);
  let shell!: SheetShell;
  const Host = defineComponent({
    setup() {
      shell = useSheetShell({
        host: host as never,
        sheets: () => [{ name: "Jan" }],
        emptySheet: (name) => ({ name }),
        showFormulas: () => undefined,
        context: () => Object.assign(recordingContext().ctx, { canvas: { width: 800, height: 600 } }) as never,
      });
      shell.attach();
      return () => h(SheetEditor, { shell });
    },
  });
  w = mount(Host, { attachTo: document.body });
  await settle();
  const field = w.find(".canvas-overlay textarea").element as HTMLTextAreaElement;
  const t = {
    shell, field,
    clip: () => String(clip),
    html: () => String(rich),
    /** ⌘C, or "Copy values only". */
    copy: async (cols: number[], values = false) => {
      shell.sel.selectRect(rect(0, cols[0]));
      for (const c of cols.slice(1)) shell.sel.addRect(rect(0, c));
      await shell.ports.copy(values);
      await settle();
    },
    /** ⌘V of plain text at J10. */
    paste: async (text = clip, html = "") => {
      shell.sel.selectRect(rect(9, 9));
      shell.focusGrid();
      const e = new Event("paste", { bubbles: true, cancelable: true });
      Object.defineProperty(e, "clipboardData", { value: { getData: (k: string) => String(k === "text/plain" ? text : html) } });
      field.dispatchEvent(e);
      await settle();
      return pasted.map((c) => c.raw ?? c.value);
    },
  };
  return t;
}

describe("a number copied here and pasted here as plain text", () => {
  it.each([false, true])("one cell, values only: %s", async (values) => {
    const t = await open();
    await t.copy([0], values);
    expect(t.clip()).toBe("12,345");
    expect(await t.paste()).toEqual([12.345]);
  });

  it.each([false, true])("cells of several ranges, values only: %s", async (values) => {
    const t = await open();
    await t.copy([0, 2, 4, 6], values);
    expect(t.clip()).toBe(values ? "12,345\t12,345\t46000\t12,345" : "12,345\t12,35\t9 thg 12\t12,345");
    expect(await t.paste()).toEqual([12.345, 12.345, 46000, "'12,345"]);
  });

  it("a text copied out of the cell editor", async () => {
    const t = await open();
    t.shell.sel.selectRect(rect(0, 0));
    t.shell.focusGrid();
    t.shell.editor.open();
    await settle();
    t.field.setSelectionRange(0, t.field.value.length);
    t.field.dispatchEvent(new Event("copy", { bubbles: true }));
    t.shell.editor.cancel();
    await settle();
    expect(await t.paste("12,345")).toEqual([12.345]);
  });

  it("a number copied out of a formula has the point of the file", async () => {
    const t = await open();
    t.shell.sel.selectRect(rect(0, 8));
    t.shell.focusGrid();
    t.shell.editor.open();
    await settle();
    expect(t.field.value).toBe("=A1*1.234");
    t.field.setSelectionRange(4, 9);
    t.field.dispatchEvent(new Event("copy", { bubbles: true }));
    t.shell.editor.cancel();
    await settle();
    expect(await t.paste("1.234")).toEqual([1.234]);
  });

  it("the HTML beside it says whose copy it is", async () => {
    const t = await open();
    const foreign = '<table><tr><td x:num="12345">12,345</td></tr></table>';
    await t.copy([2], true);
    expect(await t.paste("12,345", foreign)).toEqual([12.345]); // nothing else was copied since
    window.dispatchEvent(new Event("blur"));
    expect(await t.paste("12,345", t.html())).toEqual([12.345]);
    expect(await t.paste("12,345", foreign)).toEqual([12345]);
  });

  it("another text is from elsewhere and stays a guess of the host", async () => {
    const t = await open();
    await t.copy([0, 2]);
    expect(await t.paste("454,800")).toEqual(["454,800"]);
  });
});
