// The one text field of the grid: it waits unseen on the active cell with the grid's focus, so an
// input method gets the first letter too, and becomes the cell editor without being replaced.
// The events are the ones WebKit sends; what a real input method does needs a person.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { defineComponent, h, nextTick } from "vue";
import SheetEditor from "./SheetEditor.vue";
import { memoryShell, recordingContext } from "./sheetPort.testkit";
import type { SheetShellPort } from "./sheetEditPorts";
import { useSheetShell, type SheetShell, type SheetTools } from "./useSheetShell";

const id = (name: string) => `[data-testid="${name}"]`;
let w: VueWrapper | null = null;

beforeEach(() => {
  let frame = 0;
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => {
    queueMicrotask(() => cb(0));
    return ++frame;
  });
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

async function open(o: { tools?: SheetTools; host?: Partial<SheetShellPort>; change?: (host: SheetShellPort) => void } = {}) {
  const sheets = [
    { name: "Jan", cells: [{ row: 0, col: 0, value: "Item" }, { row: 1, col: 0, value: "Pear" }, { row: 1, col: 1, value: 12 }] },
    { name: "Feb", cells: [{ row: 0, col: 0, value: "Plum" }] },
  ];
  const memory = memoryShell(sheets, o.host);
  o.change?.(memory.host);
  let shell!: SheetShell;
  const Host = defineComponent({
    setup() {
      shell = useSheetShell({
        host: memory.host,
        sheets: () => sheets.map((s) => ({ name: s.name })),
        emptySheet: (name) => ({ name }),
        showFormulas: () => undefined,
        context: () => Object.assign(recordingContext().ctx, { canvas: { width: 800, height: 600 } }) as never,
      });
      shell.attach(o.tools);
      return () => h(SheetEditor, { shell });
    },
  });
  w = mount(Host, { attachTo: document.body });
  await settle();
  const field = w.find(".canvas-overlay textarea").element as HTMLTextAreaElement;
  const grid = w.find(id("canvas-scroller")).element as HTMLElement;
  shell.focusGrid();
  const shown = () => w!.find(id("canvas-cell-editor")).exists();
  const at = () => [shell.sel.active.value.row, shell.sel.active.value.col];
  return { ...memory, shell, field, grid, shown, at };
}

/** A key as the browser sends it; `code` 229 marks one an input method took. */
function key(target: Element, name: string, init: KeyboardEventInit = {}, code = 0) {
  const e = new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true, ...init });
  if (code) Object.defineProperty(e, "keyCode", { value: code });
  target.dispatchEvent(e);
  return e;
}

/** Text the browser puts into the field, unless `beforeinput` was cancelled. */
function insert(el: HTMLTextAreaElement, data: string, inputType = "insertText") {
  const before = new InputEvent("beforeinput", { bubbles: true, cancelable: true, data, inputType });
  el.dispatchEvent(before);
  if (before.defaultPrevented) return false;
  el.setRangeText(data, el.selectionStart, el.selectionEnd, "end");
  el.dispatchEvent(new InputEvent("input", { bubbles: true, data, inputType }));
  return true;
}

/** A letter without an input method: the browser types it when nobody cancels the key. */
function typeKey(el: HTMLTextAreaElement, name: string) {
  const e = key(el, name);
  if (!e.defaultPrevented) insert(el, name);
  return e;
}

/** A composition that shows `steps` one after the other. */
function composition(el: HTMLTextAreaElement) {
  const from = el.selectionStart;
  let last = "";
  el.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
  return {
    step(data: string) {
      el.dispatchEvent(new CompositionEvent("compositionupdate", { bubbles: true, data }));
      el.setRangeText(data, from, from + last.length, "end");
      el.dispatchEvent(new InputEvent("input", { bubbles: true, data, inputType: "insertCompositionText", isComposing: true }));
      last = data;
    },
    end() {
      el.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true, data: last }));
    },
  };
}

/** Every value the page, not the input method, writes into the field from now on. */
function writesTo(el: HTMLTextAreaElement) {
  const own = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!;
  const writes: string[] = [];
  Object.defineProperty(el, "value", { configurable: true, get: () => own.get!.call(el), set: (v: string) => (writes.push(v), own.set!.call(el, v)) });
  return writes;
}

describe("the waiting field", () => {
  it("has the grid's focus, is empty and unseen, sits on the active cell and is no open editor", async () => {
    const t = await open();
    expect(document.activeElement).toBe(t.field);
    expect(t.field.value).toBe("");
    expect(t.field.style.opacity).toBe("0");
    expect(t.field.hasAttribute("data-edit-session")).toBe(false);
    expect(t.shown()).toBe(false);
    expect(t.field.getAttribute("aria-label")).toBe("A1");
    const [left, top] = [t.field.style.left, t.field.style.top];
    t.shell.sel.select(3, 2);
    await settle();
    expect(t.field.getAttribute("aria-label")).toBe("C4");
    expect(parseFloat(t.field.style.left)).toBeGreaterThan(parseFloat(left));
    expect(parseFloat(t.field.style.top)).toBeGreaterThan(parseFloat(top));
  });

  it("the scroller hands its focus on, never scrolling to it", async () => {
    const t = await open();
    t.field.blur();
    const focus = vi.spyOn(t.field, "focus");
    t.grid.focus();
    expect(document.activeElement).toBe(t.field);
    expect(focus.mock.calls).toEqual([[{ preventScroll: true }]]);
    expect(t.grid.tabIndex).toBe(-1);
  });

  it("stays inside the view when its cell is scrolled out of it", async () => {
    const t = await open();
    t.shell.sel.select(400, 60, false, false);
    await settle();
    expect(parseFloat(t.field.style.left) + parseFloat(t.field.style.width)).toBeLessThanOrEqual(800);
    expect(parseFloat(t.field.style.top) + parseFloat(t.field.style.height)).toBeLessThanOrEqual(600);
  });
});

describe("a closed editor is never taken for an open one", () => {
  /** Closed: the focused field is empty and has no mark of an open editor. */
  function closed(t: Awaited<ReturnType<typeof open>>) {
    expect(t.shell.editor.editing.value).toBeNull();
    expect(document.activeElement).toBe(t.field);
    expect(t.field.value).toBe("");
    expect(t.field.className).toBe("canvas-cell-standby");
    expect(["data-testid", "data-edit-session", "data-mode", "data-hidden"].filter((a) => t.field.hasAttribute(a))).toEqual([]);
    expect(t.shown()).toBe(false);
  }

  it("before the first edit", async () => closed(await open()));

  it("after an edit that was cancelled, begun by typing or by F2", async () => {
    const t = await open();
    typeKey(t.field, "x");
    await settle();
    expect(t.shown()).toBe(true);
    key(t.field, "Escape");
    await settle();
    closed(t);
    key(t.field, "F2");
    await settle();
    expect(t.shown()).toBe(true);
    key(t.field, "Escape");
    await settle();
    closed(t);
  });

  it("after an edit that was written, by Enter or by leaving", async () => {
    const t = await open();
    typeKey(t.field, "x");
    key(t.field, "Enter");
    await settle();
    closed(t);
    typeKey(t.field, "y");
    await settle();
    t.grid.focus();
    await settle();
    closed(t);
    expect([t.read("Jan", 0, 0), t.read("Jan", 1, 0)]).toEqual(["x", "y"]);
  });

  it("after a composition that was cancelled, before its first letter or after it", async () => {
    const t = await open();
    composition(t.field).end();
    await settle();
    closed(t);
    // Escape empties the composition; the editor stays open and empty until the next Escape.
    const c = composition(t.field);
    c.step("đ");
    await settle();
    key(t.field, "Escape", { isComposing: true }, 229);
    c.step("");
    c.end();
    await settle();
    expect([t.shown(), t.field.value]).toEqual([true, ""]);
    key(t.field, "Escape");
    await settle();
    closed(t);
    expect(t.read("Jan", 0, 0)).toBe("Item");
  });
});

describe("the first letter", () => {
  for (const [first, steps, text] of [["d", ["d", "đ", "đa", "đă", "đăt", "đặt"], "đặt"], ["a", ["a", "ă", "ăn"], "ăn"], ["U", ["U", "Ư"], "Ư"]] as const) {
    it(`a composition that begins with "${first}" opens the editor in the same field: "${text}"`, async () => {
      const t = await open();
      const e = key(t.field, first, {}, 229);
      expect(e.defaultPrevented).toBe(false);
      const writes = writesTo(t.field);
      const focus = vi.spyOn(t.field, "focus");
      const caret = vi.spyOn(t.field, "setSelectionRange");
      const c = composition(t.field);
      await settle();
      expect(t.shown()).toBe(false);
      for (const s of steps) {
        c.step(s);
        await settle();
        expect(w!.find(id("canvas-cell-editor")).element).toBe(t.field);
        expect(t.field.value).toBe(s);
        expect(t.shell.editor.draft.value).toBe(s);
      }
      c.end();
      await settle();
      expect(writes).toEqual([]);
      expect(focus).not.toHaveBeenCalled();
      expect(caret).not.toHaveBeenCalled();
      expect(t.shell.editor.mode.value).toBe("enter");
      // The Enter that ends a composition belongs to the input method.
      key(t.field, "Enter", {}, 229);
      expect(t.shown()).toBe(true);
      key(t.field, "Enter");
      await settle();
      expect(t.read("Jan", 0, 0)).toBe(text);
      expect(t.at()).toEqual([1, 0]);
      expect([t.field.value, t.shown(), document.activeElement === t.field]).toEqual(["", false, true]);
    });
  }

  it("a composition without any key opens it too", async () => {
    const t = await open();
    const c = composition(t.field);
    c.step("ん");
    await settle();
    expect(t.shell.editor.draft.value).toBe("ん");
  });

  it("a composition given up before its first letter opens nothing, and the cell keeps its value", async () => {
    const t = await open();
    composition(t.field).end();
    await settle();
    t.field.blur();
    await settle();
    expect(t.shown()).toBe(false);
    expect(t.read("Jan", 0, 0)).toBe("Item");
  });

  for (const first of ["x", "7", "=", " "]) {
    it(`"${first}" is typed by the field, once`, async () => {
      const t = await open();
      expect(typeKey(t.field, first).defaultPrevented).toBe(false);
      await settle();
      expect([t.field.value, t.shell.editor.draft.value, t.shell.editor.mode.value]).toEqual([first, first, "enter"]);
      expect(t.field.getAttribute("data-testid")).toBe("canvas-cell-editor");
      expect(t.field.hasAttribute("data-edit-session")).toBe(true);
      key(t.field, "Escape");
      await settle();
      expect([t.field.value, t.shown()]).toEqual(["", false]);
      expect(t.read("Jan", 0, 0)).toBe("Item");
    });
  }

  it("a keyboard that types, deletes and types again works from the first letter", async () => {
    const t = await open();
    typeKey(t.field, "d");
    await settle();
    t.field.value = "";
    t.field.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "deleteContentBackward" }));
    insert(t.field, "đ");
    await settle();
    expect(t.shell.editor.draft.value).toBe("đ");
  });

  it("a key sent to the scroller itself opens the cell as before", async () => {
    const t = await open();
    expect(key(t.grid, "N", {}, 229).defaultPrevented).toBe(true);
    await settle();
    expect(t.shown()).toBe(true);
    expect([t.field.value, t.field.selectionStart, document.activeElement === t.field]).toEqual(["N", 1, true]);
  });

  it("text typed while a save runs goes into its own cells", async () => {
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    const t = await open({
      change: (host) => {
        const { writeCells } = host.edit;
        host.edit.writeCells = async (...a) => (await gate, writeCells(...a));
      },
    });
    for (const text of ["một", "đặt", "ăn"]) {
      const c = composition(t.field);
      for (let i = 1; i <= text.length; i++) c.step(text.slice(0, i));
      c.end();
      key(t.field, "Enter");
      await settle();
      expect(t.field.value).toBe("");
    }
    expect(t.shell.editor.commits.value).toBe(3);
    release();
    await vi.waitFor(() => expect(t.shell.editor.commits.value).toBe(0));
    expect([0, 1, 2].map((r) => t.read("Jan", r, 0))).toEqual(["một", "đặt", "ăn"]);
  });
});

describe("keys of a selected cell", () => {
  it("the grid's keys work, and the field stays empty", async () => {
    const t = await open();
    for (const name of ["ArrowDown", "ArrowRight", "Tab"]) expect(key(t.field, name).defaultPrevented).toBe(true);
    expect(t.at()).toEqual([1, 2]);
    t.shell.sel.select(1, 1);
    key(t.field, "Delete");
    await settle();
    expect(t.read("Jan", 1, 1)).toBe("");
    expect(key(t.field, "z", { ctrlKey: true }).defaultPrevented).toBe(true);
    await settle();
    expect(t.read("Jan", 1, 1)).toBe("12");
    expect(key(t.field, "a", { ctrlKey: true }).defaultPrevented).toBe(true);
    await settle();
    expect(t.shell.sel.isRange.value).toBe(true);
    expect(key(t.field, "Escape").defaultPrevented).toBe(false);
    expect(t.shell.sel.isRange.value).toBe(false);
    expect([t.field.value, t.shown()]).toEqual(["", false]);
  });

  it("copy and cut act on the cells", async () => {
    const writeText = vi.fn(async (_text: string) => {});
    vi.stubGlobal("navigator", Object.assign(Object.create(navigator), { clipboard: { writeText } }));
    const t = await open();
    t.shell.sel.select(1, 0);
    expect(key(t.field, "c", { ctrlKey: true }).defaultPrevented).toBe(true);
    await settle();
    expect(writeText).toHaveBeenLastCalledWith("Pear");
    expect(key(t.field, "x", { ctrlKey: true }).defaultPrevented).toBe(true);
    await settle();
    expect(writeText).toHaveBeenCalledTimes(2);
    expect([t.field.value, t.shown()]).toEqual(["", false]);
  });

  it("a paste goes to the cells, never into the field", async () => {
    const paste = vi.fn(async () => ({ fileVersion: "v2", revisionId: "r", cells: 1 }));
    const t = await open({ change: (host) => (host.edit.paste = paste as never) });
    expect(key(t.field, "v", { ctrlKey: true }).defaultPrevented).toBe(false);
    const e = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(e, "clipboardData", { value: { getData: (type: string) => (type === "text/plain" ? "9" : "") } });
    t.field.dispatchEvent(e);
    await settle();
    expect(e.defaultPrevented).toBe(true);
    expect(paste).toHaveBeenCalledTimes(1);
    expect(insert(t.field, "9", "insertFromPaste")).toBe(false);
    expect(t.shown()).toBe(false);
  });

  it("a paste into the open editor is text", async () => {
    const paste = vi.fn();
    const t = await open({ change: (host) => (host.edit.paste = paste) });
    typeKey(t.field, "x");
    await settle();
    const e = new Event("paste", { bubbles: true, cancelable: true });
    t.field.dispatchEvent(e);
    expect(e.defaultPrevented).toBe(false);
    insert(t.field, "yz", "insertFromPaste");
    expect(t.shell.editor.draft.value).toBe("xyz");
    expect(paste).not.toHaveBeenCalled();
  });

  it("F2 and Enter open on the cell's own text with the caret at its end", async () => {
    const t = await open();
    for (const name of ["F2", "Enter"]) {
      expect(key(t.field, name).defaultPrevented).toBe(true);
      await settle();
      expect([t.field.value, t.field.selectionStart, t.shell.editor.mode.value]).toEqual(["Item", 4, "edit"]);
      key(t.field, "Escape");
      await settle();
    }
  });

  it("a double click opens on the cell's own text", async () => {
    const t = await open();
    const { geometry, view } = t.shell.grid;
    const box = geometry.value!.boxes({ firstRow: 1, lastRow: 1, firstCol: 0, lastCol: 0 }, view.value)[0];
    t.grid.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, clientX: box.left + 3, clientY: box.top + 3 }));
    await settle();
    expect([t.field.value, t.shown(), document.activeElement === t.field]).toEqual(["Pear", true, true]);
  });

  it("undo, line breaks and deletions of the field itself do nothing", async () => {
    const t = await open();
    for (const type of ["historyUndo", "insertLineBreak", "insertParagraph", "deleteContentBackward", "insertFromDrop"]) expect(insert(t.field, "old", type)).toBe(false);
    // A browser that lets one through all the same.
    t.field.value = "old";
    t.field.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "historyUndo" }));
    expect([t.field.value, t.shown()]).toEqual(["", false]);
  });

  it("a host sees the grid as the target of a shortcut, and the field as that of typing in a cell", async () => {
    const t = await open();
    const targets: unknown[] = [];
    const note = (e: Event) => targets.push(e.target);
    window.addEventListener("keydown", note);
    key(t.field, "[", { metaKey: true });
    typeKey(t.field, "x");
    await settle();
    key(t.field, "[", { metaKey: true });
    window.removeEventListener("keydown", note);
    // The open editor keeps its keys to itself.
    expect(targets).toEqual([t.grid, t.grid]);
  });

  it("tools get a letter first and may take it", async () => {
    const handleKey = vi.fn((e: KeyboardEvent) => e.key === "q" && (e.preventDefault(), true));
    const t = await open({ tools: { keys: { sortFilter: { handleKey } } } });
    typeKey(t.field, "q");
    expect(t.shown()).toBe(false);
    typeKey(t.field, "r");
    await settle();
    expect(handleKey).toHaveBeenCalledTimes(2);
    expect(t.field.value).toBe("r");
  });
});

describe("a composition in the middle", () => {
  it("keeps every key from the grid and the editor", async () => {
    const t = await open();
    const c = composition(t.field);
    c.step("d");
    await settle();
    for (const name of ["ArrowDown", "ArrowLeft", "Tab", "Enter", "Escape", "F2"]) key(t.field, name, { isComposing: true }, 229);
    await settle();
    expect([t.field.value, t.shown(), ...t.at()]).toEqual(["d", true, 0, 0]);
    expect(t.shell.editor.mode.value).toBe("enter");
    c.end();
    key(t.field, "ArrowDown");
    await settle();
    expect(t.read("Jan", 0, 0)).toBe("d");
    expect(t.at()).toEqual([1, 0]);
  });

  it("a press on another cell saves the text, and the next word starts empty", async () => {
    const t = await open();
    composition(t.field).step("đ");
    await settle();
    t.grid.focus();
    t.shell.sel.select(2, 2);
    await settle();
    expect(t.read("Jan", 0, 0)).toBe("đ");
    expect([t.field.value, t.shown(), document.activeElement === t.field]).toEqual(["", false, true]);
    typeKey(t.field, "b");
    await settle();
    expect(t.field.value).toBe("b");
  });

  it("another sheet ends it and saves the text to its own sheet", async () => {
    const t = await open();
    composition(t.field).step("đ");
    await settle();
    const blur = vi.spyOn(t.field, "blur");
    t.shell.activeSheetIndex.value = 1;
    await settle();
    expect(blur).toHaveBeenCalledTimes(1);
    expect(t.read("Jan", 0, 0)).toBe("đ");
    expect(t.read("Feb", 0, 0)).toBe("Plum");
    expect([t.field.value, document.activeElement === t.field]).toEqual(["", true]);
  });

  it("a function chosen from the list ends it before the text is replaced", async () => {
    const t = await open();
    const c = composition(t.field);
    c.step("=SU");
    await settle();
    const blur = vi.spyOn(t.field, "blur");
    t.shell.editor.draft.value = "=SUM(";
    await settle();
    expect(blur).toHaveBeenCalledTimes(1);
    expect([t.field.value, t.shown()]).toEqual(["=SUM(", true]);
  });
});

describe("other owners of the focus", () => {
  it("leaving the waiting field writes nothing", async () => {
    const t = await open();
    t.field.blur();
    key(t.grid, "f", { ctrlKey: true });
    await settle();
    expect(document.activeElement).toBe(w!.find(id("canvas-find")).element);
    expect(t.seen.edited).toEqual([]);
    key(document.activeElement!, "Escape");
    await settle();
    expect(document.activeElement).toBe(t.field);
  });

  it("the formula bar keeps the focus while the field mirrors its text", async () => {
    const t = await open();
    const bar = w!.find(id("formula-input"));
    (bar.element as HTMLElement).focus();
    await settle();
    await bar.setValue("=A2");
    await settle();
    expect(document.activeElement).toBe(bar.element);
    expect([t.field.value, t.shown()]).toEqual(["=A2", true]);
    await bar.trigger("keydown", { key: "Escape" });
    await settle();
    expect([t.field.value, t.shown(), document.activeElement === t.field]).toEqual(["", false, true]);
    expect(t.seen.edited).toEqual([]);
  });

  it("a formula typed into the waiting field points with the arrows", async () => {
    const t = await open();
    t.shell.sel.select(3, 1);
    typeKey(t.field, "=");
    await settle();
    key(t.field, "ArrowUp");
    await settle();
    expect(t.field.value).toBe("=B3");
    expect(t.shown()).toBe(true);
  });
});

describe("a cell that cannot be edited", () => {
  it("a composition on a file that is only shown leaves nothing behind but the notice", async () => {
    const file = { ...memoryShell([]).host.file, editableFormat: () => false, name: () => "old.ods" };
    const t = await open({ host: { file, readOnlyFormat: () => true } });
    const c = composition(t.field);
    c.step("đ");
    expect(t.field.value).toBe("đ");
    c.end();
    await settle();
    expect([t.field.value, t.shown()]).toEqual(["", false]);
    expect(w!.find(id("canvas-notice")).text()).toContain("canvas_legacy_save_as");
  });

  it("a letter during another program's write is dropped; the word being composed is kept once it ends", async () => {
    let busy = true;
    const t = await open({ host: { busy: () => busy } });
    typeKey(t.field, "x");
    await settle();
    expect([t.field.value, t.shown()]).toEqual(["", false]);
    w!.unmount();
    w = null;

    // `busy` is read anew: nothing in this host is reactive, so a save of the grid itself stands in for it.
    busy = false;
    const u = await open();
    u.shell.editor.saving.value = true;
    const c = composition(u.field);
    c.step("đ");
    expect(u.shown()).toBe(false);
    expect(u.field.value).toBe("đ");
    u.shell.editor.saving.value = false;
    c.step("đặ");
    c.step("đặt");
    c.end();
    await settle();
    expect(u.shell.editor.draft.value).toBe("đặt");
  });
});

describe("typing on while the last text is still being checked", () => {
  /** A host whose checks answer when told to, by the text they are about. */
  async function checked() {
    const answers = new Map<string, { yes: (v: boolean | "cancel") => void; fail: (e: unknown) => void }>();
    const validate = vi.fn((_sheet: string, _row: number, _col: number, value: string) => new Promise<boolean | "cancel">((yes, fail) => answers.set(value, { yes, fail })));
    const t = await open({ tools: { validate } });
    t.shell.sel.select(3, 0);
    /** Types a text and presses Enter, without waiting for its check. */
    const enter = async (text: string) => {
      for (const c of text) typeKey(t.field, c);
      await nextTick();
      key(t.field, "Enter");
      await nextTick();
    };
    const answer = async (text: string, v: boolean | "cancel") => {
      answers.get(text)!.yes(v);
      await settle();
    };
    const notice = () => (w!.find(id("canvas-notice")).exists() ? w!.find(id("canvas-notice")).text() : "");
    return { ...t, validate, answers, enter, answer, notice };
  }

  it("the next letter belongs to the next cell; nothing is written before its check has ended", async () => {
    const t = await checked();
    await t.enter("a");
    typeKey(t.field, "b");
    await settle();
    expect([t.field.value, t.shell.editor.draft.value, t.shown()]).toEqual(["b", "b", true]);
    expect(t.at()).toEqual([4, 0]);
    expect(t.seen.edited).toEqual([]);
    await t.answer("a", true);
    expect(t.seen.edited).toEqual(["Jan!3,0=a"]);
    expect(t.field.value).toBe("b");
    key(t.field, "Enter");
    await t.answer("b", true);
    expect(t.seen.edited).toEqual(["Jan!3,0=a", "Jan!4,0=b"]);
    expect(t.at()).toEqual([5, 0]);
  });

  it("keys of three cells in one tick: every text in its own cell, written in order", async () => {
    const t = await checked();
    typeKey(t.field, "a");
    key(t.field, "Enter");
    typeKey(t.field, "b");
    key(t.field, "Enter");
    typeKey(t.field, "c");
    expect([t.field.value, t.shell.editor.draft.value, ...t.at()]).toEqual(["c", "c", 5, 0]);
    await settle();
    await t.answer("b", true);
    expect(t.seen.edited).toEqual([]);
    await t.answer("a", true);
    expect(t.seen.edited).toEqual(["Jan!3,0=a", "Jan!4,0=b"]);
    expect([t.field.value, t.shown()]).toEqual(["c", true]);
    key(t.field, "Enter");
    await t.answer("c", true);
    expect(t.seen.edited).toEqual(["Jan!3,0=a", "Jan!4,0=b", "Jan!5,0=c"]);
  });

  it("modifiers alone, and Enter or Tab held down, do nothing: one move, one write", async () => {
    const t = await checked();
    await t.enter("a");
    for (const k of ["Shift", "Meta", "Control", "Alt"]) key(t.field, k);
    for (const k of ["Enter", "Tab"]) key(t.field, k, { repeat: true });
    await settle();
    expect(t.shell.editor.checking.value).toBe(true);
    expect(t.at()).toEqual([3, 0]);
    await t.answer("a", true);
    expect(t.validate).toHaveBeenCalledTimes(1);
    expect(t.seen.edited).toEqual(["Jan!3,0=a"]);
    expect(t.at()).toEqual([4, 0]);
    expect(t.shown()).toBe(false);
  });

  it("Escape gives the text up: a yes that comes later writes nothing, and the cell can be typed again", async () => {
    const t = await checked();
    await t.enter("a");
    key(t.field, "Escape");
    await settle();
    expect(t.shown()).toBe(false);
    const late = t.answers.get("a")!;
    await t.enter("c");
    late.yes(true);
    await settle();
    expect(t.seen.edited).toEqual([]);
    await t.answer("c", true);
    expect(t.seen.edited).toEqual(["Jan!3,0=c"]);
  });

  it("a composition announced by its key stays whole, whenever the answer comes", async () => {
    const t = await checked();
    await t.enter("a");
    key(t.field, "d", {}, 229);
    await nextTick();
    expect(t.field.value).toBe("");
    const c = composition(t.field);
    c.step("d");
    const writes = writesTo(t.field);
    c.step("đ");
    await t.answer("a", true);
    c.step("đặ");
    c.step("đặt");
    expect(writes).toEqual([]);
    c.end();
    await settle();
    expect(t.seen.edited).toEqual(["Jan!3,0=a"]);
    expect([t.field.value, t.shell.editor.draft.value]).toEqual(["đặt", "đặt"]);
    expect(t.at()).toEqual([4, 0]);
  });

  it("a composition without a key stays whole too, and does not take the text before it along", async () => {
    const t = await checked();
    await t.enter("abc");
    t.field.setSelectionRange(3, 3);
    const writes = writesTo(t.field);
    const c = composition(t.field);
    c.step("đ");
    await settle();
    expect(t.shell.editor.draft.value).toBe("đ");
    await t.answer("abc", true);
    c.step("đặt");
    await settle();
    expect(writes).toEqual([]);
    c.end();
    await settle();
    expect(t.seen.edited).toEqual(["Jan!3,0=abc"]);
    expect([t.field.value, t.shell.editor.draft.value]).toEqual(["đặt", "đặt"]);
    expect(t.at()).toEqual([4, 0]);
  });

  it("text without a key and without a composition goes to the next cell", async () => {
    const t = await checked();
    await t.enter("abc");
    t.field.setSelectionRange(3, 3);
    insert(t.field, "xyz");
    await settle();
    expect([t.field.value, t.shell.editor.draft.value]).toEqual(["xyz", "xyz"]);
    await t.answer("abc", true);
    expect(t.seen.edited).toEqual(["Jan!3,0=abc"]);
  });

  it("a refused text waits until the next cell is done, then is back in its own", async () => {
    const t = await checked();
    await t.enter("bad");
    typeKey(t.field, "o");
    await settle();
    await t.answer("bad", false);
    // The cell being typed keeps the field and its text.
    typeKey(t.field, "k");
    await settle();
    expect([t.field.value, t.shell.editor.draft.value]).toEqual(["ok", "ok"]);
    expect(t.shell.editor.kept.value.map((k) => k.value)).toEqual(["bad"]);
    expect(t.notice()).toContain("Jan!A4: bad");
    key(t.field, "Enter");
    await t.answer("ok", true);
    expect(t.seen.edited).toEqual(["Jan!4,0=ok"]);
    expect([t.shown(), t.field.value, ...t.at()]).toEqual([true, "bad", 3, 0]);
  });

  it("two refused texts in a row both come back, one after the other", async () => {
    const t = await checked();
    await t.enter("bad1");
    await t.enter("bad2");
    typeKey(t.field, "x");
    await settle();
    await t.answer("bad1", false);
    await t.answer("bad2", false);
    expect(t.shell.editor.kept.value.map((k) => k.value)).toEqual(["bad1", "bad2"]);
    key(t.field, "Escape");
    await settle();
    expect([t.field.value, ...t.at()]).toEqual(["bad1", 3, 0]);
    key(t.field, "Escape");
    await settle();
    expect([t.field.value, ...t.at()]).toEqual(["bad2", 4, 0]);
    expect(t.seen.edited).toEqual([]);
  });

  it("Cancel in the host's dialog drops the text that was left, nothing else", async () => {
    const t = await checked();
    await t.enter("bad");
    typeKey(t.field, "x");
    await settle();
    await t.answer("bad", "cancel");
    expect(t.shell.editor.kept.value).toEqual([]);
    expect(t.field.value).toBe("x");
    expect(t.seen.edited).toEqual([]);
  });

  it("the answer comes on another sheet: a yes writes to the old one, a no is said and waits there", async () => {
    const t = await checked();
    await t.enter("a");
    t.shell.activeSheetIndex.value = 1;
    await settle();
    expect(t.shown()).toBe(false);
    expect(t.at()).toEqual([0, 0]);
    await t.answer("a", true);
    expect(t.seen.edited).toEqual(["Jan!3,0=a"]);
    expect(t.at()).toEqual([0, 0]);

    t.shell.activeSheetIndex.value = 0;
    await settle();
    t.shell.sel.select(5, 0);
    await t.enter("bad");
    t.shell.activeSheetIndex.value = 1;
    await settle();
    await t.answer("bad", false);
    expect(t.notice()).toContain("Jan!A6: bad");
    expect(t.shown()).toBe(false);
    t.shell.activeSheetIndex.value = 0;
    await settle();
    expect([t.shown(), t.field.value, ...t.at()]).toEqual([true, "bad", 5, 0]);
  });

  it("an open cell whose check begins with the change of sheet does not stay open over the other sheet", async () => {
    const t = await checked();
    for (const c of "bad") typeKey(t.field, c);
    await settle();
    t.shell.activeSheetIndex.value = 1;
    await settle();
    await t.answer("bad", false);
    expect(t.shown()).toBe(false);
    expect(t.notice()).toContain("Jan!A4: bad");
  });

  it("a press on another cell leaves the check like a key, and the selection stays where it was pressed", async () => {
    const t = await checked();
    await t.enter("a");
    t.grid.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true, cancelable: true, button: 0, clientX: 300, clientY: 130 }));
    await settle();
    const pressed = t.at();
    expect(pressed).not.toEqual([3, 0]);
    expect(pressed).not.toEqual([4, 0]);
    expect(t.shown()).toBe(false);
    await t.answer("a", true);
    expect(t.seen.edited).toEqual(["Jan!3,0=a"]);
    expect(t.at()).toEqual(pressed);
  });

  it("a check that fails keeps the text and says why, left or not", async () => {
    const t = await checked();
    await t.enter("a");
    typeKey(t.field, "b");
    await settle();
    t.answers.get("a")!.fail(new Error("no answer from the disk"));
    await settle();
    expect(t.notice()).toContain("no answer from the disk");
    expect(t.shell.editor.kept.value.map((k) => k.value)).toEqual(["a"]);
    expect(t.field.value).toBe("b");
    expect(t.seen.edited).toEqual([]);
  });

  it("a key in the formula bar during the check goes to the next cell in the grid", async () => {
    const t = await checked();
    for (const c of "abc") typeKey(t.field, c);
    await nextTick();
    const bar = document.createElement("textarea");
    // Part of the edit session, as the formula bar is: its focus does not end the edit.
    bar.setAttribute("data-edit-session", "");
    document.body.append(bar);
    bar.addEventListener("keydown", (e) => t.shell.editor.handleEditorKey(e));
    bar.focus();
    key(bar, "Enter");
    await nextTick();
    expect(t.shell.editor.checking.value).toBe(true);
    // The browser runs microtasks between the key and its text, which goes to the focused field.
    key(bar, "x");
    await nextTick();
    expect(document.activeElement).toBe(t.field);
    insert(t.field, "x");
    await settle();
    bar.remove();
    expect([t.field.value, t.shell.editor.draft.value, ...t.at()]).toEqual(["x", "x", 4, 0]);
    await t.answer("abc", true);
    expect(t.seen.edited).toEqual(["Jan!3,0=abc"]);
  });

  it("the grid never keeps the focus during the check, so a key always reaches the field", async () => {
    const t = await checked();
    await t.enter("a");
    expect(t.shell.editor.checking.value).toBe(true);
    t.shell.scroller.value!.focus();
    expect(document.activeElement).toBe(t.field);
    typeKey(t.field, "b");
    await settle();
    expect(t.shell.editor.draft.value).toBe("b");
    await t.answer("a", true);
    expect(t.seen.edited).toEqual(["Jan!3,0=a"]);
  });

  it("tells the host's list validation whose check it runs", async () => {
    let checkOf!: (sheet: string, row: number, col: number, value: string) => string;
    const t = await open({ tools: { validate: () => new Promise(() => {}), keys: { validation: { handleKey: () => false, follow: (of) => (checkOf = of) } } } });
    typeKey(t.field, "a");
    await nextTick();
    key(t.field, "Enter");
    expect(checkOf("Jan", 0, 0, "a")).toBe("open");
    typeKey(t.field, "b");
    expect(checkOf("Jan", 0, 0, "a")).toBe("left");
  });

  it("counts as unsaved work until the check has answered", async () => {
    const t = await checked();
    await t.enter("a");
    expect(t.shell.editor.checking.value).toBe(true);
    typeKey(t.field, "b");
    await settle();
    expect([t.shell.editor.checking.value, t.shell.editor.commits.value]).toEqual([false, 1]);
    await t.answer("a", true);
    expect(t.shell.editor.commits.value).toBe(0);
  });
});
