// A cell's text whose write is refused because another writer changed the file: it waits in the bar
// once the user has gone on, else it is back in its cell; only Enter writes it. Through the real
// editor over a workbook in memory that other writers change too.
import { NUMBERS_EN_US, NUMBERS_VI_VN } from "amba-office-render";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { cellA1 } from "amba-office-render";
import { defineComponent, h, nextTick, ref } from "vue";
import SheetEditor from "./SheetEditor.vue";
import { memoryShell, recordingContext } from "./sheetPort.testkit";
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

async function open(validate?: (value: string) => boolean | Promise<boolean>, locale: string | (() => string) = "en") {
  const sheets = [
    { name: "Jan", cells: [...["Item", "pen", "cup", "jar", "box", "tin", "end"].map((value, row) => ({ row, col: 0, value })), { row: 1, col: 1, value: "old" }, { row: 5, col: 1, value: "far" }] },
    { name: "Feb", cells: [{ row: 0, col: 0, value: "f" }] },
  ];
  const memory = memoryShell(sheets);
  const { edit } = memory.host;
  let version = "v1";
  const real = async (sheet: string, cells: unknown) => {
    const res = await edit.writeCells(sheet, cells as never, "");
    version = res.fileVersion;
    return res;
  };
  const writes: string[] = [];
  /** The signs each write says for itself. */
  const signs: unknown[] = [];
  /** Holds the next write until the returned function is called. */
  let gate: Promise<void> | null = null;
  let fail: unknown = null;
  const host = {
    ...memory.host,
    locale: typeof locale === "string" ? () => locale : locale,
    edit: {
      ...edit,
      async writeCells(sheet: string, cells: Array<{ row: number; col: number; value: string; numbers?: unknown }>, base: string) {
        signs.push(cells[0].numbers);
        writes.push(cells.map((c) => `${sheet}!${cellA1(c.row, c.col)}=${c.value}`).join());
        const wait = gate;
        gate = null;
        await wait;
        if (fail) {
          const e = fail;
          fail = null;
          throw e;
        }
        if (base !== version) throw { kind: "conflict", message: "changed" };
        return real(sheet, cells);
      },
    },
  };
  let shell!: SheetShell;
  const Host = defineComponent({
    setup() {
      shell = useSheetShell({
        host: host as never,
        sheets: () => sheets.map((s) => ({ name: s.name })),
        emptySheet: (name) => ({ name }),
        showFormulas: () => undefined,
        context: () => Object.assign(recordingContext().ctx, { canvas: { width: 800, height: 600 } }) as never,
      });
      shell.attach(validate ? { validate: (_s: string, _r: number, _c: number, v: string) => validate(v) } : {});
      return () => h(SheetEditor, { shell });
    },
  });
  w = mount(Host, { attachTo: document.body });
  await settle();
  const field = w.find(".canvas-overlay textarea").element as HTMLTextAreaElement;
  const at = (row: number, col: number) => (shell.sel.select(row, col), shell.focusGrid());
  at(1, 1);
  const press = (key: string) => field.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
  const type = async (text: string) => {
    for (const c of text) {
      press(c);
      field.setRangeText(c, field.selectionStart, field.selectionEnd, "end");
      field.dispatchEvent(new InputEvent("input", { bubbles: true, data: c, inputType: "insertText" }));
    }
    await nextTick();
  };
  const find = (id: string) => w!.find(`[data-testid='canvas-kept${id}']`);
  return {
    shell, sheets, writes, signs, type, at, find,
    key: async (k: string) => (press(k), settle()),
    /** Someone else writes B2 (or another cell). */
    outside: (value: string, row = 1, col = 1) => real("Jan", [{ row, col, value }]),
    slow: () => {
      let go!: () => void;
      gate = new Promise<void>((r) => (go = r));
      return async () => (go(), settle());
    },
    /** The time it takes to read the bar. */
    readBar: () => void vi.spyOn(Date, "now").mockReturnValue(Date.now() + 5000),
    refuse: (e: unknown) => (fail = e),
    /** The open cell and its text. */
    cell: () => (shell.editor.editing.value ? [cellA1(shell.editor.editing.value.row, shell.editor.editing.value.col), field.value] : null),
    selected: () => cellA1(shell.sel.active.value.row, shell.sel.active.value.col),
    bar: () => (find("").exists() ? find("-text").text() : null),
    /** Types and presses Enter; the write is refused, and the bar leads back into the cell. */
    refused: async (text: string) => {
      await type(text);
      press("Enter");
      await settle();
      expect(shell.editor.editing.value).toBeNull();
      await find("-back").trigger("click");
      await settle();
    },
    press: async (id: string) => (await find(`-${id}`).trigger("click"), settle()),
    read: (row = 1, col = 1) => memory.read("Jan", row, col),
  };
}

describe("a decimal number in the Vietnamese editor", () => {
  /** B2 opened with F2 on 12.34, as a host shows it; `range` of its text is selected and `text` comes in. */
  async function edited(range: [number, number], text: string, inputType: string) {
    const t = await open(undefined, "vi");
    t.shell.sel.select(1, 1);
    await t.outside("12,34");
    await t.shell.grid.reload();
    await settle();
    await t.key("F2");
    const el = w!.find("[data-testid='canvas-cell-editor']").element as HTMLTextAreaElement;
    expect(el.value).toBe("12,34");
    el.setSelectionRange(...range);
    el.dispatchEvent(new InputEvent("beforeinput", { bubbles: true, cancelable: true, data: text, inputType }));
    el.setRangeText(text, el.selectionStart, el.selectionEnd, "end");
    el.dispatchEvent(new InputEvent("input", { bubbles: true, data: text, inputType }));
    await t.key("Enter");
    return t.writes;
  }

  it("an edit is written as it stands, typed or pasted", async () => {
    expect(await edited([5, 5], "5", "insertText")).toEqual(["Jan!B2=12,345"]);
    w?.unmount();
    expect(await edited([1, 5], ",234", "insertFromPaste")).toEqual(["Jan!B2=1,234"]);
  });

  it("a new number over all of it is written as typed, typed or pasted", async () => {
    expect(await edited([0, 5], "1.234", "insertText")).toEqual(["Jan!B2=1.234"]);
    w?.unmount();
    expect(await edited([0, 5], "1.234", "insertFromPaste")).toEqual(["Jan!B2=1.234"]);
  });

  it("a text that came back after the signs changed is written as it was meant", async () => {
    const locale = ref("vi");
    const t = await open(undefined, () => locale.value);
    await t.outside("theirs", 3, 3);
    await t.refused("1.234");
    expect([t.cell(), t.bar()]).toEqual([["B2", "1.234"], "canvas_kept_open B2"]);
    locale.value = "en";
    await settle();
    expect(t.cell()).toEqual(["B2", "1.234"]);
    expect(t.shell.editor.owed()).toEqual([{ sheet: "Jan", row: 1, col: 1, value: "1.234", numbers: NUMBERS_VI_VN }]);
    // The same digits, but another number by now.
    expect([t.shell.editor.writes("1.234"), t.shell.editor.writes("1234")]).toEqual([false, true]);
    await t.key("Enter");
    expect(t.writes).toEqual(["Jan!B2=1.234", "Jan!B2=1.234"]);
    expect(t.signs).toEqual([undefined, NUMBERS_VI_VN]);
  });

  it("the bar asks nothing when the other writer wrote the same number", async () => {
    const t = await open(undefined, "vi");
    await t.outside("12,34");
    await t.shell.grid.reload();
    await settle();
    await t.key("F2");
    t.shell.editor.draft.value = "12,345";
    await t.outside("12,345");
    await t.key("Enter");
    await settle();
    expect([t.read(), t.bar()]).toEqual(["12,345", null]);
  });
});

describe("a cell's text while another writer changes the file", () => {
  it("another cell was changed: the bar leads back to the text, and Enter writes it on the new state", async () => {
    const t = await open();
    await t.outside("theirs", 3, 3);
    await t.refused("mine");
    expect([t.cell(), t.read(), t.bar()]).toEqual([["B2", "mine"], "old", "canvas_kept_open B2"]);
    await t.key("Enter");
    expect([t.cell(), t.read(), t.read(3, 3), t.bar(), t.writes.length]).toEqual([null, "mine", "theirs", null, 2]);
  });

  it("the same cell was changed: the bar shows their text, and only Enter replaces it", async () => {
    const t = await open();
    await t.outside("theirs");
    await t.refused("mine");
    expect([t.cell(), t.read(), t.bar()]).toEqual([["B2", "mine"], "theirs", "canvas_kept_changed B2 theirs"]);
    // Pressed twice in a row, for the next row: nobody has read it yet.
    await t.key("Enter");
    expect([t.cell(), t.read(), t.writes.length, t.bar()]).toEqual([["B2", "mine"], "theirs", 1, "canvas_kept_changed B2 theirs"]);
    t.readBar();
    await t.key("Enter");
    expect([t.read(), t.bar()]).toEqual(["mine", null]);
  });

  it("while its cell is still being read, Enter waits: what it holds is not known", async () => {
    const t = await open();
    const go = t.slow();
    await t.type("mine");
    await t.key("Enter");
    t.at(5, 1);
    await t.outside("theirs");
    await go();
    const loaded = vi.spyOn(t.shell.grid, "isLoaded").mockReturnValue(false);
    let answer!: () => void;
    vi.spyOn(t.shell.grid, "cellLoaded").mockReturnValue(new Promise((r) => (answer = () => r(null))));
    await t.press("back");
    await t.key("Enter");
    expect([t.cell(), t.writes.length]).toEqual([["B2", "mine"], 1]);
    loaded.mockRestore();
    answer();
    t.shell.grid.dataVersion.value++;
    await settle();
    expect(t.bar()).toBe("canvas_kept_changed B2 theirs");
    await t.key("Enter");
    expect(t.writes).toHaveLength(1);
    t.readBar();
    await t.key("Enter");
    expect(t.read()).toBe("mine");
  });

  it("the same cell was emptied: the bar says so", async () => {
    const t = await open();
    await t.outside("");
    await t.refused("mine");
    expect(t.bar()).toBe("canvas_kept_emptied B2");
  });

  it("the text the cell had before can be put back over theirs", async () => {
    const t = await open();
    await t.outside("theirs");
    await t.refused("mine");
    t.shell.editor.draft.value = "old";
    t.readBar();
    await t.key("Enter");
    expect(t.read()).toBe("old");
  });

  it("Esc gives the text up: the file stays as the other side wrote it", async () => {
    const t = await open();
    await t.outside("theirs");
    await t.refused("mine");
    await t.key("Escape");
    expect([t.cell(), t.bar(), t.read(), t.writes.length]).toEqual([null, null, "theirs", 1]);
  });

  it("a press on another cell writes nothing: the text waits in the bar, which leads back", async () => {
    const t = await open();
    await t.outside("theirs");
    await t.refused("mine");
    w!.find("[data-testid='canvas-scroller']").element.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true, cancelable: true, button: 0, clientX: 300, clientY: 130 }));
    (w!.find("[data-testid='canvas-scroller']").element as HTMLElement).focus();
    await settle();
    expect([t.cell(), t.read(), t.writes.length, t.bar()]).toEqual([null, "theirs", 1, "canvas_kept_waiting B2 mine"]);
    // Other cells are typed and written meanwhile, and the grid stays with them.
    t.at(8, 0);
    await t.type("more");
    await t.key("Enter");
    expect([t.read(8, 0), t.selected(), t.bar()]).toEqual(["more", "A10", "canvas_kept_waiting B2 mine"]);
    await t.press("back");
    expect([t.cell(), t.selected(), t.bar()]).toEqual([["B2", "mine"], "B2", "canvas_kept_changed B2 theirs"]);
    t.readBar();
    await t.key("Enter");
    expect([t.read(), t.bar()]).toEqual(["mine", null]);
  });

  it("refused when another cell is selected already: the selection stays, the bar names the cell", async () => {
    const t = await open();
    const go = t.slow();
    await t.type("mine");
    await t.key("Enter");
    t.at(5, 1);
    await t.outside("theirs");
    await go();
    expect([t.cell(), t.selected(), t.bar(), t.read()]).toEqual([null, "B6", "canvas_kept_waiting B2 mine", "theirs"]);
    await t.press("back");
    expect(t.cell()).toEqual(["B2", "mine"]);
  });

  it("refused while another cell is typed: that one keeps the keys, nothing is written by itself", async () => {
    const t = await open();
    const go = t.slow();
    await t.type("mine");
    await t.key("Enter");
    await t.type("next");
    await t.outside("theirs");
    await go();
    expect([t.cell(), t.bar(), t.read()]).toEqual([["B3", "next"], "canvas_kept_waiting B2 mine", "theirs"]);
    expect(t.writes).toEqual(["Jan!B2=mine"]);
  });

  it("the bar copies the text, and discards it", async () => {
    const writeText = vi.fn(async (_s: string) => {});
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
    const t = await open();
    const go = t.slow();
    await t.type("mine");
    await t.key("Enter");
    t.at(5, 1);
    await t.outside("theirs");
    await go();
    await t.press("copy");
    expect([writeText.mock.calls, t.bar()]).toEqual([[["mine"]], "canvas_kept_waiting B2 mine"]);
    await t.press("discard");
    expect([t.bar(), t.read(), t.shell.editor.owed()]).toEqual([null, "theirs", []]);
  });

  it("another sheet is shown: the text waits for its own, and the bar leads there", async () => {
    const t = await open();
    await t.outside("theirs");
    await t.refused("mine");
    t.shell.activeSheetIndex.value = 1;
    await settle();
    expect([t.cell(), t.bar(), t.read(), t.writes.length]).toEqual([null, "canvas_kept_waiting Jan!B2 mine", "theirs", 1]);
    await t.press("back");
    expect([t.shell.activeSheetIndex.value, t.cell()]).toEqual([0, ["B2", "mine"]]);
  });

  it("the file is being written, or the write fails: the same", async () => {
    for (const e of [{ kind: "busy", message: "busy" }, { kind: "failed", message: "disk full" }]) {
      const t = await open();
      t.refuse(e);
      await t.refused("mine");
      expect([t.cell(), t.bar(), t.read()]).toEqual([["B2", "mine"], "canvas_kept_open B2", "old"]);
      w!.unmount();
    }
  });

  it("F2 on the cell opens the waiting text; a new text typed there takes its place", async () => {
    const t = await open();
    const go = t.slow();
    await t.type("mine");
    await t.key("Enter");
    t.at(5, 1);
    await t.outside("theirs");
    await go();
    t.at(1, 1);
    await t.key("F2");
    expect(t.cell()).toEqual(["B2", "mine"]);
    (w!.find("[data-testid='canvas-scroller']").element as HTMLElement).focus();
    await settle();
    t.at(1, 1);
    await t.type("new");
    await t.key("Enter");
    expect([t.read(), t.bar()]).toEqual(["new", null]);
  });

  it("what waits is owed when the grid goes away, wherever it is", async () => {
    const t = await open();
    await t.outside("theirs");
    await t.refused("mine");
    const owed = [{ sheet: "Jan", row: 1, col: 1, value: "mine", numbers: NUMBERS_EN_US }];
    expect(t.shell.editor.owed()).toEqual(owed);
    // Also when it reads as the cell did before.
    t.shell.editor.draft.value = "old";
    expect(t.shell.editor.owed()).toEqual([{ ...owed[0], value: "old" }]);
    t.shell.editor.draft.value = "mine";
    (w!.find("[data-testid='canvas-scroller']").element as HTMLElement).focus();
    await settle();
    expect(t.shell.editor.owed()).toEqual(owed);
    t.shell.editor.forget();
    await settle();
    expect([t.shell.editor.owed(), t.bar()]).toEqual([[], null]);
  });

  /** Types a text its rule refuses after the user has gone on: it is back in B2, with the focus. */
  async function refusedByRule() {
    let no!: () => void;
    const t = await open((v) => (v === "bad" ? new Promise((r) => (no = () => r(false))) : true));
    await t.type("bad");
    await t.key("Enter");
    t.shell.editor.leaveCheck();
    no();
    await settle();
    expect([t.cell(), t.writes]).toEqual([["B2", "bad"], []]);
    return t;
  }
  const pressElsewhere = async () => {
    (w!.find("[data-testid='canvas-scroller']").element as HTMLElement).focus();
    await settle();
  };

  it("a text its input rule refused, corrected, then pressed elsewhere: one write", async () => {
    const t = await refusedByRule();
    t.shell.editor.draft.value = "good";
    await pressElsewhere();
    expect([t.cell(), t.read(), t.writes, t.bar()]).toEqual([null, "good", ["Jan!B2=good"], null]);
    expect(t.shell.editor.undoStack.value).toHaveLength(1);
  });

  it("refused while the cell is typed anew: the new text is written, the refused one does not come back", async () => {
    let no!: () => void;
    const t = await open((v) => (v === "bad" ? new Promise((r) => (no = () => r(false))) : true));
    await t.type("bad");
    await t.key("Enter");
    t.shell.editor.leaveCheck();
    await settle();
    t.at(1, 1);
    await settle();
    await t.type("good");
    no();
    await settle();
    await t.key("Enter");
    expect([t.cell(), t.read(), t.writes, t.bar()]).toEqual([null, "good", ["Jan!B2=good"], null]);
  });

  it("the same with another sheet shown: one write, into its own cell", async () => {
    const t = await refusedByRule();
    t.shell.editor.draft.value = "good";
    t.shell.activeSheetIndex.value = 1;
    await settle();
    expect([t.cell(), t.read(), t.writes, t.bar()]).toEqual([null, "good", ["Jan!B2=good"], null]);
  });

  it("the same after another writer changed the file: it waits", async () => {
    const t = await refusedByRule();
    t.shell.editor.draft.value = "good";
    await t.outside("theirs");
    await t.shell.grid.reload();
    await settle();
    await pressElsewhere();
    expect([t.cell(), t.read(), t.writes, t.bar()]).toEqual([null, "theirs", [], "canvas_kept_waiting B2 good"]);
  });

  it("a text back after a conflict, edited, then pressed elsewhere: it waits for Enter", async () => {
    const t = await open();
    await t.outside("theirs", 3, 3);
    await t.refused("mine");
    t.shell.editor.draft.value = "mine too";
    await pressElsewhere();
    expect([t.cell(), t.read(), t.writes.length, t.bar()]).toEqual([null, "old", 1, "canvas_kept_waiting B2 mine too"]);
  });

  it("Enter on such a text whose rule still checks it: going elsewhere does not take the Enter back", async () => {
    let yes: (() => void) | null = null;
    let slow = false;
    const t = await open(() => (slow ? new Promise((r) => (yes = () => r(true))) : true));
    await t.outside("theirs", 3, 3);
    await t.refused("mine");
    slow = true;
    await t.key("Enter");
    await pressElsewhere();
    t.shell.activeSheetIndex.value = 1;
    await settle();
    yes!();
    await settle();
    expect([t.cell(), t.read(), t.bar()]).toEqual([null, "mine", null]);
  });

  it("nothing refused: one write, no bar, one undo step", async () => {
    const t = await open();
    await t.type("mine");
    await t.key("Enter");
    expect([t.writes, t.bar(), t.selected(), t.shell.editor.undoStack.value.length]).toEqual([["Jan!B2=mine"], null, "B3", 1]);
  });
});
