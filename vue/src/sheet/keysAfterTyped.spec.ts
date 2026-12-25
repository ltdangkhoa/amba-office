// A value typed and committed, then the next key at once, on the element that has the focus and
// over a host that takes its time. Whatever the value is waiting for at that moment: undo takes this
// value back, nothing before it, and redo brings it again; every other key acts on the next cell,
// waits, or a notice says that it did not.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { defineComponent, h, nextTick } from "vue";
import SheetEditor from "./SheetEditor.vue";
import SheetValidationList from "./SheetValidationList.vue";
import type { SheetShellPort } from "./sheetEditPorts";
import { memoryShell, recordingContext } from "./sheetPort.testkit";
import { useSheetFormat } from "./useSheetFormat";
import { useSheetResize, type SheetResize } from "./useSheetResize";
import { useSheetShell, type SheetShell } from "./useSheetShell";
import { useSheetValidation } from "./useSheetValidation";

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
  document.querySelector<HTMLElement>('[data-testid="confirm-dialog-confirm"]')?.click();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

/** Everything started is over, also what ends with a timer of no length. */
async function settle() {
  for (let i = 0; i < 6; i++) {
    await new Promise((go) => setTimeout(go, 2));
    await flushPromises();
  }
}

/** Calls wait while held, and run in order once let go. */
function gate() {
  let held = false;
  let waiting: Array<() => void> = [];
  return {
    hold: () => void (held = true),
    letGo() {
      held = false;
      for (const go of waiting.splice(0)) go();
    },
    count: () => waiting.length,
    pass: () => (held ? new Promise<void>((go) => (waiting = [...waiting, go])) : Promise.resolve()),
  };
}

async function open(errorStyle: "stop" | "warning" = "stop") {
  const sheets = [{ name: "S", cells: [{ row: 0, col: 0, value: 1 }, { row: 1, col: 0, value: 2 }, { row: 5, col: 0, value: 3 }, { row: 1, col: 1, value: "x" }, { row: 2, col: 3, value: 5 }] }];
  const memory = memoryShell(sheets);
  const rules = gate();
  const writes = gate();
  const formats: string[] = [];
  /** How many writes were on their way together, at most. */
  const together = { now: 0, most: 0 };
  const alone = async <T>(write: () => Promise<T>) => {
    together.most = Math.max(together.most, ++together.now);
    try {
      return await write();
    } finally {
      together.now--;
    }
  };
  const { edit } = memory.host;
  // Column B has a list, no other cell has.
  const list = { items: ["Red", "Green"], truncated: false, allowBlank: true, showErrorMessage: true, errorStyle, errorTitle: null, error: null };
  const host: SheetShellPort = {
    ...memory.host,
    edit: {
      ...edit,
      readValidationList: async (_sheet, _row, col) => (await rules.pass(), col === 1 ? list : null),
      readCellFormat: async () => ({ bold: false }) as never,
      format: async (_sheet, areas, action) => {
        formats.push(`${JSON.stringify(action)} ${areas.map((a) => `${a.firstRow},${a.firstCol}`)}`);
        return { fileVersion: shell.grid.layout.value!.fileVersion, revisionId: "f", cleared: 0 } as never;
      },
      writeCells: (...a) => alone(async () => (await writes.pass(), edit.writeCells(...a))),
      resize: (_sheet, cols, _rows, base) =>
        alone(async () => {
          await flushPromises();
          return { ...(await edit.revertOwnerEdit("", base)), cols: cols.map((c) => ({ ...c, previous: 8 })), rows: [] } as never;
        }),
    },
  };
  let shell!: SheetShell;
  let resize!: SheetResize;
  const Host = defineComponent({
    setup() {
      shell = useSheetShell({
        host,
        sheets: () => sheets.map((s) => ({ name: s.name })),
        emptySheet: (name) => ({ name }),
        showFormulas: () => undefined,
        context: () => Object.assign(recordingContext().ctx, { canvas: { width: 800, height: 600 } }) as never,
      });
      const validation = useSheetValidation(shell);
      const bar = useSheetFormat({
        editor: shell.editor,
        edit: host.edit,
        file: host.file,
        sheetName: () => "S",
        locale: () => "en",
        active: () => shell.sel.active.value,
        selection: () => shell.sel.usedRange.value,
        fileVersion: () => shell.grid.layout.value?.fileVersion,
        text: (key) => key,
        notify: (key) => shell.showNotice(key),
      });
      resize = useSheetResize({
        edit: host.edit,
        geometry: shell.grid.geometry,
        view: shell.grid.view,
        scroller: shell.scroller,
        sheetName: () => "S",
        selection: () => shell.sel.range.value,
        showFormulas: () => false,
        canResize: () => true,
        saving: () => shell.editor.saving.value,
        grid: { ...shell.grid, previewSizes: () => ({ settle() {}, drop() {} }), textWidth: () => 10 } as never,
        editor: shell.editor,
        label: () => "",
      });
      shell.attach({ keys: { validation, cellActions: bar }, validate: validation.allows });
      return () => h(SheetEditor, { shell }, { "overlay-front": () => h(SheetValidationList, { shell, validation }) });
    },
  });
  w = mount(Host, { attachTo: document.body });
  await settle();
  shell.focusGrid();
  let cancelled = false;
  /** A key as the browser sends it, to the focused element; true when the browser then types it. */
  const press = (name: string, init: KeyboardEventInit = {}) => {
    const e = new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true, ...init });
    document.activeElement!.dispatchEvent(e);
    cancelled = e.defaultPrevented;
    return !e.defaultPrevented && name.length === 1 && !init.metaKey;
  };
  /** Text the browser types: into the element that has the focus now. */
  const insert = (data: string) => {
    const el = document.activeElement as HTMLTextAreaElement;
    el.setRangeText(data, el.selectionStart, el.selectionEnd, "end");
    el.dispatchEvent(new InputEvent("input", { bubbles: true, data, inputType: "insertText" }));
  };
  const key = (name: string, init: KeyboardEventInit = {}) => void (press(name, init) && insert(name));
  const undo = () => key("z", { metaKey: true });
  const redo = () => key("z", { metaKey: true, shiftKey: true });
  const cells = () => [memory.read("S", 0, 0), memory.read("S", 5, 0)];
  // An earlier value in A6, which no undo below may touch.
  shell.sel.select(5, 0);
  await settle();
  key("9");
  key("Enter");
  await settle();
  shell.sel.select(0, 0);
  await settle();
  expect(cells()).toEqual(["1", "9"]);
  const listed = () => [...w!.element.querySelectorAll('[role="option"]')].map((el) => el.textContent!.trim());
  const at = () => [shell.sel.active.value.row, shell.sel.active.value.col];
    /** Another writer puts a row above all others. */
  const insertedOutside = async () => {
    await edit.writeCells("S", [], "");
    for (const c of sheets[0].cells) c.row++;
    void shell.grid.reload();
    await settle();
  };
  return { ...memory, shell, resize, together, insertedOutside, formats, listed, at, rules, writes, press, taken: () => cancelled, insert, key, undo, redo, cells };
}

type Sheet = Awaited<ReturnType<typeof open>>;

/** Brings the grid to the moment named, with 7 typed into A1 and Enter pressed; answers how it goes on. */
const moments: Record<string, (t: Sheet) => Promise<() => void>> = {
  "nothing awaited yet, all keys in one go": async (t) => {
    t.key("7");
    t.key("Enter");
    return () => {};
  },
  "the value is still being checked": async (t) => {
    // The cell's rule is asked for again once the file has a new version.
    t.shell.sel.select(1, 0);
    t.rules.hold();
    t.key("8");
    t.key("Enter");
    t.rules.letGo();
    await settle();
    t.undo();
    await settle();
    t.rules.hold();
    t.shell.sel.select(0, 0);
    await settle();
    t.key("7");
    t.key("Enter");
    await settle();
    expect(t.shell.editor.checking.value).toBe(true);
    return () => t.rules.letGo();
  },
  "the write waits for the one before it": async (t) => {
    t.shell.sel.select(1, 0);
    await settle();
    t.writes.hold();
    t.key("2");
    t.key("Enter");
    await settle();
    t.shell.sel.select(0, 0);
    await settle();
    t.key("7");
    t.key("Enter");
    await settle();
    expect([t.writes.count(), t.shell.editor.checking.value]).toEqual([1, false]);
    return () => t.writes.letGo();
  },
  "the write runs": async (t) => {
    t.writes.hold();
    t.key("7");
    t.key("Enter");
    await settle();
    expect(t.writes.count()).toBe(1);
    return () => t.writes.letGo();
  },
};
for (const turns of [0, 1, 2, 3, 5, 8, 13]) {
  moments[`the write has just answered (${turns} turns ago)`] = async (t) => {
    t.writes.hold();
    t.key("7");
    t.key("Enter");
    await settle();
    t.writes.letGo();
    for (let i = 0; i < turns; i++) await Promise.resolve();
    return () => {};
  };
}

describe("undo and redo right after a typed value", () => {
  for (const [name, reach] of Object.entries(moments)) {
    it(`${name}: undo takes the value back, redo brings it again`, async () => {
      const t = await open();
      const goOn = await reach(t);
      t.undo();
      await nextTick();
      goOn();
      await settle();
      expect(t.cells()).toEqual(["1", "9"]);
      t.redo();
      await settle();
      expect(t.cells()).toEqual(["7", "9"]);
    });

    it(`${name}: undo and redo pressed together leave the value`, async () => {
      const t = await open();
      const goOn = await reach(t);
      t.undo();
      t.redo();
      await nextTick();
      goOn();
      await settle();
      expect(t.cells()).toEqual(["7", "9"]);
      t.undo();
      await settle();
      expect(t.cells()).toEqual(["1", "9"]);
    });
  }
});

describe("while the value typed in the formula bar is still being checked", () => {
  /** 7 typed into A1 in the bar and Enter pressed; its check has not answered, and the bar has the focus. */
  async function inBar() {
    const t = await open();
    t.rules.hold();
    // The rule was read when the cell was selected: a new version of the file asks again.
    t.shell.sel.select(1, 0);
    await settle();
    const bar = w!.find('[data-testid="formula-input"]').element as HTMLTextAreaElement;
    bar.focus();
    await settle();
    bar.setSelectionRange(0, bar.value.length);
    t.key("7");
    t.key("Enter");
    await settle();
    expect([t.shell.editor.checking.value, document.activeElement === bar]).toEqual([true, true]);
    return t;
  }
  const a2 = (t: Sheet) => t.read("S", 1, 0);

  it("undo takes the value back, redo brings it again", async () => {
    const t = await inBar();
    t.undo();
    t.rules.letGo();
    await settle();
    expect([a2(t), ...t.cells()]).toEqual(["2", "1", "9"]);
    t.redo();
    await settle();
    expect([a2(t), ...t.cells()]).toEqual(["7", "1", "9"]);
  });

  it("F2 opens the next cell", async () => {
    const t = await inBar();
    t.key("F2");
    t.rules.letGo();
    await settle();
    expect([a2(t), t.shell.editor.editing.value?.row]).toEqual(["7", 2]);
  });

  it("a letter begins the next cell and does not reach the value", async () => {
    const t = await inBar();
    expect(t.press("8")).toBe(true);
    // The browser runs microtasks between the key and its text.
    await nextTick();
    t.insert("8");
    t.rules.letGo();
    await settle();
    expect([a2(t), t.shell.editor.editing.value?.row, t.shell.editor.draft.value]).toEqual(["7", 2, "8"]);
  });
});

describe("the undo button while the value is still being checked", () => {
  it("takes the value back, not the one before it; the redo button brings it again", async () => {
    const t = await open();
    const goOn = await moments["the value is still being checked"](t);
    void t.shell.editor.undo();
    await nextTick();
    goOn();
    await settle();
    expect(t.cells()).toEqual(["1", "9"]);
    void t.shell.editor.redo();
    await settle();
    expect(t.cells()).toEqual(["7", "9"]);
  });
});

describe("the next key after a typed value", () => {
  /** Red typed into B1 and Enter pressed, held at the moment named; B2 is next. */
  async function typed(moment: string, text = "Red", style?: "stop" | "warning") {
    const t = await open(style);
    const held = moment === "the value is still being checked" ? t.rules : t.writes;
    held.hold();
    t.shell.sel.select(0, 1);
    await settle();
    for (const c of text) t.key(c);
    t.key("Enter");
    await settle();
    expect([t.shell.editor.checking.value, t.writes.count()]).toEqual(held === t.rules ? [true, 0] : [false, 1]);
    const goOn = async () => {
      held.letGo();
      await settle();
      if (text === "Red") expect(t.read("S", 0, 1)).toBe("Red");
    };
    return { ...t, goOn };
  }

  for (const moment of ["the value is still being checked", "the write runs"]) {
    it(`${moment}: Alt+↓ opens the next cell's list, which stays`, async () => {
      const t = await typed(moment);
      t.key("ArrowDown", { altKey: true });
      await t.goOn();
      expect([t.listed(), t.at()]).toEqual([["Red", "Green"], [1, 1]]);
    });

    it(`${moment}: an arrow moves on from the next cell`, async () => {
      const t = await typed(moment);
      t.key("ArrowDown");
      t.key("ArrowRight");
      await t.goOn();
      expect(t.at()).toEqual([2, 2]);
    });

    it(`${moment}: F2 opens the next cell, a letter begins it`, async () => {
      const t = await typed(moment);
      t.key("F2");
      await t.goOn();
      expect([t.shell.editor.editing.value?.row, t.shell.editor.draft.value]).toEqual([1, "x"]);
      t.key("Escape");
      const u = await typedAgain(moment);
      u.key("G");
      await u.goOn();
      expect([u.shell.editor.editing.value?.row, u.shell.editor.draft.value]).toEqual([1, "G"]);
    });

    it(`${moment}: Delete empties the next cell`, async () => {
      const t = await typed(moment);
      t.key("Delete");
      await t.goOn();
      expect(t.read("S", 1, 1)).toBe("");
    });

    it(`${moment}: a format is refused with a notice, and works afterwards`, async () => {
      const t = await typed(moment);
      t.key("b", { metaKey: true });
      expect([t.formats, t.shell.notice.value]).toEqual([[], "canvas_edit_busy_notice"]);
      await t.goOn();
      t.key("b", { metaKey: true });
      await settle();
      expect(t.formats).toHaveLength(1);
      expect(t.formats[0]).toContain(" 1,1");
    });
  }

  /** The cells, the selection and the open cell. */
  const seen = (t: Sheet) => ({
    cells: [0, 1, 2, 3].map((r) => [0, 1, 2, 3, 4, 5].map((c) => t.read("S", r, c))),
    at: t.at(),
    open: t.shell.editor.editing.value && [t.shell.editor.editing.value.row, t.shell.editor.editing.value.col, t.shell.editor.draft.value],
  });
  type Key = [string, KeyboardEventInit?];
  const shift = { shiftKey: true };
  const rows: Record<string, Key[]> = {
    "Enter, 8": [["Enter"], ["8"]],
    "Enter, 8, Enter": [["Enter"], ["8"], ["Enter"]],
    "Tab, Tab": [["Tab"], ["Tab"]],
    "Tab, 8, Tab": [["Tab"], ["8"], ["Tab"]],
    "Shift+Enter, 8": [["Enter", shift], ["8"]],
    "Shift+Tab, 8, Enter": [["Tab", shift], ["8"], ["Enter"]],
  };
  for (const [name, keys] of Object.entries(rows)) {
    it(`${name} after the first Enter: the same as with a pause after every key and no rule`, async () => {
      const slow = await open();
      slow.shell.sel.select(1, 3);
      await settle();
      for (const k of [["7"], ["Enter"], ...keys] as Key[]) {
        slow.key(...k);
        await settle();
      }
      const expected = seen(slow);
      for (const moment of ["the value is still being checked", "the write runs"]) {
        w!.unmount();
        const t = await open();
        const held = moment === "the value is still being checked" ? t.rules : t.writes;
        held.hold();
        t.shell.sel.select(1, 3);
        await settle();
        t.key("7");
        t.key("Enter");
        await settle();
        // Keys as fast as they come: only the browser's microtasks run between two.
        for (const k of keys) {
          t.key(...k);
          await nextTick();
        }
        held.letGo();
        await settle();
        expect(seen(t), moment).toEqual(expected);
      }
    });
  }

  it("Enter held down goes on nowhere until the check has answered", async () => {
    const t = await typed("the value is still being checked");
    for (let i = 0; i < 3; i++) t.key("Enter", { repeat: true });
    await t.goOn();
    expect(seen(t)).toMatchObject({ at: [1, 1], open: null });
  });

  it("Enter and Tab after a value the rule refuses write nothing; the text is back in its cell", async () => {
    for (const keys of [["Enter"], ["Tab"], ["Tab", "Tab"], ["Enter", "Escape"]]) {
      if (w) w.unmount();
      const t = await typed("the value is still being checked", "bad");
      const before = seen(t).cells;
      for (const k of keys) t.key(k);
      await t.goOn();
      // The next cell, opened by Enter, is closed first.
      if (t.shell.editor.draft.value !== "bad") t.key("Escape");
      await settle();
      expect([seen(t).cells, seen(t).open], keys.join()).toEqual([before, [0, 1, "bad"]]);
      expect([t.writes.count(), t.seen.edited.filter((e) => e.startsWith("S!0,1") || e.startsWith("S!1,"))]).toEqual([0, []]);
    }
  });

  /** The three answers of the open question, and Enter as the browser sends it: a button that has the focus is clicked, unless the key was taken. */
  const answer = (id: "confirm" | "no" | "cancel") => document.querySelector<HTMLButtonElement>(`[data-testid="confirm-dialog-${id}"]`);
  async function enterOnButton(t: Sheet, init: KeyboardEventInit = {}) {
    const focused = document.activeElement as HTMLElement;
    t.press("Enter", init);
    if (!t.taken() && focused instanceof HTMLButtonElement) focused.click();
    await settle();
  }
  const odd = (t: Sheet) => t.seen.edited.filter((e) => e.includes("odd"));

  it("with the question of a warning open, Enter says No: nothing is written, the text is back in its cell", async () => {
    const t = await typed("the value is still being checked", "odd", "warning");
    const before = seen(t).cells;
    await t.goOn();
    expect(document.activeElement).toBe(answer("no"));
    await enterOnButton(t);
    expect(answer("no")).toBeNull();
    expect(seen(t)).toMatchObject({ cells: before, at: [0, 1], open: [0, 1, "odd"] });
    expect([t.read("S", 0, 1), odd(t), t.writes.count()]).toEqual(["", [], 0]);
    // The text takes the keys again: Esc drops it.
    t.key("Escape");
    await settle();
    expect([seen(t).at, seen(t).open]).toEqual([[0, 1], null]);
  });

  it("Yes, with Tab and Enter or by a click, writes the value once and moves once", async () => {
    for (const how of ["Tab and Enter", "a click"]) {
      if (w) w.unmount();
      const t = await typed("the value is still being checked", "odd", "warning");
      await t.goOn();
      if (how === "a click") {
        answer("confirm")!.click();
        await settle();
      } else {
        // Tab is left to the browser, which goes on to the button after No.
        t.press("Tab");
        expect(t.taken()).toBe(false);
        const next = document.activeElement!.nextElementSibling as HTMLElement;
        expect(next).toBe(answer("confirm"));
        next.focus();
        await enterOnButton(t);
      }
      expect(seen(t), how).toMatchObject({ at: [1, 1], open: null });
      expect([t.read("S", 0, 1), odd(t)], how).toEqual(["odd", ["S!0,1=odd"]]);
    }
  });

  it("Enter held down leaves the question open", async () => {
    const t = await typed("the value is still being checked", "odd", "warning");
    await t.goOn();
    for (let i = 0; i < 3; i++) await enterOnButton(t, { repeat: true });
    expect(document.activeElement).toBe(answer("no"));
    expect(odd(t)).toEqual([]);
  });

  for (const moment of ["the value is still being checked", "the write runs"]) {
    it(`${moment}: ⌘C copies the next cell, not the value just typed`, async () => {
      const writeText = vi.fn(async (_text: string) => {});
      vi.stubGlobal("navigator", Object.assign(Object.create(navigator), { clipboard: { writeText } }));
      const t = await typed(moment);
      t.key("c", { metaKey: true });
      await t.goOn();
      expect(writeText.mock.calls).toEqual([["x"]]);
    });
  }

  it("a column width chosen during the check waits for the value's write: never two writes at once", async () => {
    const t = await typed("the value is still being checked");
    t.key("F2");
    t.key("Escape");
    const sized = t.resize.resizeTo({ axis: "col", index: 3, start: 0, size: 80 }, 200);
    await settle();
    expect(t.together.most).toBe(1);
    t.writes.hold();
    t.rules.letGo();
    await settle();
    expect([t.writes.count(), t.together.now]).toEqual([1, 1]);
    t.writes.letGo();
    expect(await sized).toBe(true);
    await settle();
    expect(t.together.most).toBe(1);
    // The value of A6, this one and the width.
    expect([t.read("S", 0, 1), t.shell.editor.undoStack.value.length]).toEqual(["Red", 3]);
  });

  it("an open list closes when another writer moves the rows; the owner's own write elsewhere leaves it open", async () => {
    const t = await open();
    t.shell.sel.select(1, 1);
    await settle();
    t.key("ArrowDown", { altKey: true });
    await t.shell.editor.send((base) => t.host.edit.writeCells("S", [{ row: 3, col: 0, value: "own" }], base));
    await settle();
    expect([t.read("S", 3, 0), t.listed()]).toEqual(["own", ["Red", "Green"]]);
    await t.insertedOutside();
    expect(t.listed()).toEqual([]);
    expect(t.read("S", 2, 1)).toBe("x");
  });

  function typedAgain(moment: string) {
    w!.unmount();
    return typed(moment);
  }

  it("Alt+↓ on a cell just selected waits for its rule; without a list it moves on as an arrow", async () => {
    const t = await open();
    t.rules.hold();
    t.shell.sel.select(1, 1);
    await settle();
    t.key("ArrowDown", { altKey: true });
    expect([t.at(), t.listed()]).toEqual([[1, 1], []]);
    t.rules.letGo();
    await settle();
    expect([t.at(), t.listed()]).toEqual([[1, 1], ["Red", "Green"]]);
    t.key("Escape");
    t.rules.hold();
    t.shell.sel.select(1, 2);
    await settle();
    t.key("ArrowDown", { altKey: true });
    t.rules.letGo();
    await settle();
    expect(t.at()).toEqual([2, 2]);
  });
});
