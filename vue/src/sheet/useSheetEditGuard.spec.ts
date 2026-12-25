// The guard of a file the grid only shows: which keys count as an edit, the prompt of a read-only
// format on every blocked edit, and the hint of a locked file shown once. And the order in which
// the grid's parts get a key, for the keys more than one of them uses.
import { describe, expect, it, vi } from "vitest";
import { ref } from "vue";
import { useSheetEditGuard } from "./useSheetEditGuard";
import type { SheetEditor } from "./useSheetEditor";
import { useSheetKeys } from "./useSheetKeys";
import type { useSheetSelection } from "./useSheetSelection";

const key = (k: string, init: KeyboardEventInit = {}) => new KeyboardEvent("keydown", { key: k, cancelable: true, ...init });
const paste = () => new Event("paste", { cancelable: true }) as ClipboardEvent;

function setup(state: { legacy?: boolean; locked?: boolean }) {
  const prompt = vi.fn();
  const lockedPrompt = vi.fn();
  return { guard: useSheetEditGuard({ legacy: () => !!state.legacy, locked: () => !!state.locked, prompt, lockedPrompt }), prompt, lockedPrompt };
}

describe("useSheetEditGuard", () => {
  it("lets every edit of an editable file through", () => {
    const { guard, prompt, lockedPrompt } = setup({});
    const e = key("a");
    expect(guard.handleKey(e)).toBe(false);
    expect(e.defaultPrevented).toBe(false);
    expect(guard.onPaste(paste())).toBe(false);
    expect(guard.block()).toBe(false);
    expect(prompt).not.toHaveBeenCalled();
    expect(lockedPrompt).not.toHaveBeenCalled();
  });

  it("stops the keys that edit and prompts each time", () => {
    const { guard, prompt } = setup({ legacy: true });
    const edits = [key("a"), key(" "), key("F2"), key("Enter"), key("Delete"), key("Backspace"), key("x", { metaKey: true }), key("V", { ctrlKey: true })];
    for (const e of edits) {
      expect(guard.handleKey(e), e.key).toBe(true);
      expect(e.defaultPrevented, e.key).toBe(true);
    }
    expect(prompt).toHaveBeenCalledTimes(edits.length);
    expect(guard.onPaste(paste())).toBe(true);
    expect(guard.block()).toBe(true);
    expect(prompt).toHaveBeenCalledTimes(edits.length + 2);
  });

  it("leaves reading keys alone: moves, copy, find, Shift+Enter, Shift+Space, Alt and an IME", () => {
    const { guard, prompt } = setup({ legacy: true });
    const reads = [key("ArrowDown"), key("Escape"), key("Tab"), key("c", { metaKey: true }), key("f", { ctrlKey: true }), key("Enter", { shiftKey: true }), key(" ", { shiftKey: true }), key("a", { altKey: true }), key("a", { isComposing: true })];
    for (const e of reads) {
      expect(guard.handleKey(e), e.key).toBe(false);
      expect(e.defaultPrevented, e.key).toBe(false);
    }
    expect(prompt).not.toHaveBeenCalled();
  });

  it("stops every edit of a locked file and hints once", () => {
    const { guard, prompt, lockedPrompt } = setup({ locked: true });
    expect(guard.handleKey(key("a"))).toBe(true);
    expect(guard.handleKey(key("Delete"))).toBe(true);
    expect(guard.onPaste(paste())).toBe(true);
    expect(guard.block()).toBe(true);
    expect(lockedPrompt).toHaveBeenCalledTimes(1);
    expect(prompt).not.toHaveBeenCalled();
  });

  it("a read-only format wins over the lock", () => {
    const { guard, prompt, lockedPrompt } = setup({ legacy: true, locked: true });
    expect(guard.block()).toBe(true);
    expect(prompt).toHaveBeenCalledTimes(1);
    expect(lockedPrompt).not.toHaveBeenCalled();
  });
});

/** The grid's keys with every tool a recorder: `takes` names the ones that use the key. */
function keys(takes: string[], { range = false } = {}) {
  const asked: string[] = [];
  const tool = (name: string) => (asked.push(name), takes.includes(name));
  const handles = (name: string) => ({ handleKey: () => tool(name) });
  const select = vi.fn();
  const { onKeyDown } = useSheetKeys({
    legacy: handles("guard"),
    validation: handles("validation"),
    sheetTabs: handles("sheetTabs"),
    ports: { handleMenuKey: () => tool("menu"), copy: vi.fn(), cutSelection: vi.fn() },
    sortFilter: handles("sortFilter"),
    zoom: handles("zoom"),
    editOps: handles("editOps"),
    spill: handles("spill"),
    cellActions: handles("cellActions"),
    find: { open: vi.fn() },
    replace: { show: vi.fn() },
    editor: { editable: ref(true), handleGridKey: () => tool("editor") } as unknown as SheetEditor,
    sel: { isRange: ref(range), active: ref({ row: 2, col: 1 }), select, handleKey: () => tool("selection") } as unknown as ReturnType<typeof useSheetSelection>,
    showFormulas: ref(false),
    drawings: handles("drawings"),
  });
  return { press: (e: KeyboardEvent) => (onKeyDown(e), asked), select };
}

describe("useSheetKeys: who gets a key first", () => {
  const upToDrawings = ["validation", "menu", "sortFilter", "guard", "drawings"];

  it("Delete: the selected drawing, then a spilled cell, then the cell actions, then the editor", () => {
    expect(keys(["drawings", "spill", "cellActions", "editor"]).press(key("Delete"))).toEqual(upToDrawings);
    expect(keys(["spill", "cellActions", "editor"]).press(key("Delete"))).toEqual([...upToDrawings, "zoom", "spill"]);
    expect(keys(["cellActions", "editor"]).press(key("Delete"))).toEqual([...upToDrawings, "zoom", "spill", "cellActions"]);
    expect(keys(["editor"]).press(key("Delete"))).toEqual([...upToDrawings, "zoom", "spill", "cellActions", "editOps", "sheetTabs", "editor"]);
  });

  it("Delete in a file the grid only shows stops at the guard", () => {
    expect(keys(["guard", "drawings", "spill"]).press(key("Delete"))).toEqual(["validation", "menu", "sortFilter", "guard"]);
  });

  it("Escape: an open list, the drawing, the cut mark, and last a range collapses", () => {
    expect(keys(["validation", "drawings", "editOps"]).press(key("Escape"))).toEqual(["validation"]);
    expect(keys(["drawings", "editOps"]).press(key("Escape"))).toEqual(upToDrawings);
    const cut = keys(["editOps"], { range: true });
    expect(cut.press(key("Escape")).at(-1)).toBe("editOps");
    expect(cut.select).not.toHaveBeenCalled();
    const free = keys(["selection"], { range: true });
    expect(free.press(key("Escape"))).not.toContain("selection");
    expect(free.select).toHaveBeenCalledWith(2, 1, false, false);
  });

  it("Shift+F10 opens the menu before any tool but an open list", () => {
    const e = key("F10", { shiftKey: true });
    expect(keys(["menu", "sortFilter", "guard"]).press(e)).toEqual(["validation", "menu"]);
    expect(keys(["validation", "menu"]).press(e)).toEqual(["validation"]);
  });
});
