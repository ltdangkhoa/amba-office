// List validation, spills and the note on computed values over the real shell and a workbook in
// memory: the ▾ button and list, Excel's alerts with every answer, the outline of a spill.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import type { SpreadsheetSpillRange, SpreadsheetValidationList } from "amba-office-render";
import { defineComponent, h, nextTick } from "vue";
import ComputedValueChip from "./ComputedValueChip.vue";
import SheetEditor from "./SheetEditor.vue";
import SheetSpillOutline from "./SheetSpillOutline.vue";
import SheetValidationList from "./SheetValidationList.vue";
import type { SheetShellPort } from "./sheetEditPorts";
import { memoryShell, recordingContext } from "./sheetPort.testkit";
import { useSheetComputedNote } from "./useSheetComputedNote";
import { useSheetShell, type SheetShell } from "./useSheetShell";
import { useSheetSpill } from "./useSheetSpill";
import { useSheetValidation, type SheetValidation } from "./useSheetValidation";

const id = (name: string) => `[data-testid="${name}"]`;
let w: VueWrapper | null = null;

beforeEach(() => {
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => (queueMicrotask(() => cb(0)), 1));
  vi.stubGlobal("cancelAnimationFrame", () => {});
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(800);
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(600);
});

afterEach(async () => {
  w?.unmount();
  w = null;
  document.querySelector<HTMLElement>(id("confirm-dialog-confirm"))?.click();
  await flushPromises();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function settle() {
  for (let i = 0; i < 8; i++) {
    await flushPromises();
    await nextTick();
  }
}

const rule = (over: Partial<SpreadsheetValidationList> = {}): SpreadsheetValidationList => ({
  items: ["Red", "Green", "Blue"],
  truncated: false,
  allowBlank: true,
  showErrorMessage: true,
  errorStyle: "stop",
  errorTitle: null,
  error: "Pick a colour",
  ...over,
});

/** Column B has `found` as its rule; D2:D4 is a spill; A3 has no stored value, A4 failed, A5's may be old. */
async function open(found: SpreadsheetValidationList | null = rule(), spills: SpreadsheetSpillRange[] = [], reads = true) {
  const sheets = [
    {
      name: "S",
      cells: [
        { row: 0, col: 1, value: "Green" },
        { row: 1, col: 3, value: 1, formula: "SEQUENCE(3)" },
        { row: 2, col: 0, value: 5, formula: "SUM(D:D)", amba: "" },
        { row: 3, col: 0, value: "#AMBA?", formula: "FOO(1)", amba: "unsupported function FOO" },
        { row: 4, col: 0, value: 12, formula: "FOO(2)", outdated: true },
      ],
    },
  ];
  const memory = memoryShell(sheets);
  const asked: unknown[] = [];
  const host: SheetShellPort = {
    ...memory.host,
    edit: Object.assign(memory.host.edit, reads && {
      readValidationList: async (...a: [string, number, number, string?]) => (asked.push(a), a[2] === 1 ? found : null),
      readSpills: async () => spills,
    }),
  };
  let shell!: SheetShell;
  let validation!: SheetValidation;
  const Host = defineComponent({
    setup() {
      shell = useSheetShell({
        host,
        sheets: () => sheets.map((s) => ({ name: s.name })),
        emptySheet: (name) => ({ name }),
        showFormulas: () => undefined,
        context: () => Object.assign(recordingContext().ctx, { canvas: { width: 800, height: 600 } }) as never,
      });
      validation = useSheetValidation(shell);
      const spill = useSheetSpill(shell);
      shell.attach({ keys: { validation, spill }, validate: validation.allows, spilledFormula: () => spill.spilledFormula.value });
      const note = useSheetComputedNote(shell);
      return () =>
        h(SheetEditor, { shell, hasChips: !!note.value }, {
          chips: () => note.value && h(ComputedValueChip, { note: note.value }),
          "overlay-middle": () => h(SheetSpillOutline, { spill }),
          "overlay-front": () => h(SheetValidationList, { shell, validation }),
        });
    },
  });
  w = mount(Host, { attachTo: document.body });
  await settle();
  const field = w.find(".canvas-overlay textarea").element as HTMLTextAreaElement;
  shell.focusGrid();
  const press = async (name: string, init: KeyboardEventInit = {}) => {
    field.dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true, ...init }));
    await settle();
  };
  /** Types a text into B`row + 1` and presses Enter. */
  const enter = async (row: number, text: string) => {
    shell.sel.select(row, 1);
    await settle();
    shell.editor.open(text);
    await settle();
    await press("Enter");
  };
  const select = async (row: number, col: number) => (shell.sel.select(row, col), settle());
  return { ...memory, shell, validation, asked, press, enter, select };
}

const dialog = () => document.querySelector<HTMLElement>(id("confirm-dialog"));
const answer = async (which: "confirm" | "no" | "cancel") => {
  document.querySelector<HTMLElement>(id(`confirm-dialog-${which}`))!.click();
  await settle();
};

describe("the list of a validated cell", () => {
  it("shows its button on the cell only; Alt+Down opens it on the cell's value and Enter writes the pick", async () => {
    const t = await open();
    expect(w!.find(id("canvas-validation-btn")).exists()).toBe(false);
    await t.select(0, 1);
    expect(w!.find(id("canvas-validation-btn")).exists()).toBe(true);
    await t.press("ArrowDown", { altKey: true });
    expect(w!.find(".vd-item.active").text()).toBe("Green");
    await t.press("ArrowDown");
    await t.press("Enter");
    expect(t.seen.edited).toEqual(["S!0,1=Blue"]);
    expect(t.asked[0]).toEqual(["S", 0, 0, "en"]);
  });

  it("a host without the reads has no rules, no spills and writes what is typed", async () => {
    const t = await open(null, [], false);
    await t.enter(0, "Purple");
    expect(t.seen.edited).toEqual(["S!0,1=Purple"]);
    expect(w!.find(id("canvas-validation-btn")).exists()).toBe(false);
  });
});

describe("the alerts", () => {
  it("a text with half an emoji is asked and written without it", async () => {
    const t = await open(rule({ truncated: true }));
    const listAccepts = vi.fn(async (..._: unknown[]) => true);
    Object.assign(t.host.edit, { listAccepts });
    await t.enter(0, "Pur\ud83dple");
    expect(listAccepts.mock.calls.map((c) => c.filter((a) => /^Pur/.test(`${a}`)))).toEqual([["Purple"]]);
    expect(t.seen.edited).toEqual(["S!0,1=Purple"]);
  });

  it("stop: OK goes back to the text, and nothing is written", async () => {
    const t = await open();
    await t.enter(0, "Purple");
    expect(dialog()!.dataset.kind).toBe("alert");
    expect(dialog()!.textContent).toContain("canvas_validation_title");
    expect(dialog()!.textContent).toContain("Pick a colour");
    await answer("confirm");
    expect([t.shell.editor.draft.value, !!t.shell.editor.editing.value]).toEqual(["Purple", true]);
    expect(t.seen.edited).toEqual([]);
  });

  it("warning: No goes back to the text, Cancel and Esc drop it, Yes writes it", async () => {
    const t = await open(rule({ errorStyle: "warning", errorTitle: "Colours" }));
    await t.enter(0, "Purple");
    expect(dialog()!.dataset.kind).toBe("confirm");
    expect(dialog()!.textContent).toContain("Colours");
    expect(dialog()!.textContent).toContain("Pick a colour\ncanvas_validation_continue");
    await answer("no");
    expect([t.shell.editor.draft.value, !!t.shell.editor.editing.value]).toEqual(["Purple", true]);
    await t.press("Enter");
    await answer("cancel");
    expect(t.shell.editor.editing.value).toBeNull();
    await t.enter(0, "Purple");
    document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    await settle();
    expect([dialog(), t.shell.editor.editing.value, t.seen.edited]).toEqual([null, null, []]);
    await t.enter(0, "Purple");
    await answer("confirm");
    expect(t.seen.edited).toEqual(["S!0,1=Purple"]);
  });

  it("information: OK writes, Cancel drops, and there is no No", async () => {
    const t = await open(rule({ errorStyle: "information" }));
    await t.enter(0, "Purple");
    expect(document.querySelector(id("confirm-dialog-no"))).toBeNull();
    expect(document.activeElement).toBe(document.querySelector(id("confirm-dialog-confirm")));
    await answer("cancel");
    expect([t.shell.editor.editing.value, t.seen.edited]).toEqual([null, []]);
    await t.enter(0, "Purple");
    await answer("confirm");
    expect(t.seen.edited).toEqual(["S!0,1=Purple"]);
  });

  it("still comes, and still counts, when the grid closed during the check", async () => {
    const t = await open(rule({ errorStyle: "warning" }));
    await t.select(0, 1);
    t.shell.editor.open("Purple");
    void t.shell.editor.commit("down");
    w!.unmount();
    w = null;
    await settle();
    expect(dialog()!.textContent).toContain("Pick a colour");
    await answer("confirm");
    expect(t.seen.edited).toEqual(["S!0,1=Purple"]);
  });
});

describe("spills", () => {
  const spill = { firstRow: 1, firstCol: 3, lastRow: 3, lastCol: 3, formula: "SEQUENCE(3)" };

  it("outlines the range, shows the anchor's formula dimmed and refuses Delete on a part", async () => {
    const t = await open(null, [spill]);
    expect(w!.find(id("canvas-spill-range")).exists()).toBe(false);
    await t.select(2, 3);
    expect(w!.find(id("canvas-spill-range")).attributes("data-range")).toBe("1,3,3,3");
    expect([t.shell.activeValue.value, t.shell.dimmed.value]).toEqual(["=SEQUENCE(3)", true]);
    await t.press("Delete");
    expect(w!.find(id("canvas-notice")).text()).toContain("canvas_spill_part_locked");
    expect(t.seen.edited).toEqual([]);
    await t.select(1, 3);
    expect(t.shell.dimmed.value).toBe(false);
  });
});

describe("the note on a computed value", () => {
  it("tells computed from failed, names the function, and is absent elsewhere", async () => {
    const t = await open(null);
    expect(w!.find(id("canvas-amba-computed")).exists()).toBe(false);
    await t.select(2, 0);
    expect(w!.find(id("canvas-amba-computed")).attributes("data-failed")).toBe("0");
    expect(w!.find(id("canvas-amba-label")).text()).toBe("canvas_amba_computed");
    await t.select(3, 0);
    expect(w!.find(id("canvas-amba-computed")).attributes("data-failed")).toBe("1");
    expect(w!.html()).toContain("canvas_amba_failed");
  });

  it("a saved value that may be out of date stays shown, with its own label and tip", async () => {
    const t = await open(null);
    await t.select(4, 0);
    expect(w!.find(id("canvas-amba-computed")).attributes("data-failed")).toBe("1");
    expect(w!.find(id("canvas-amba-label")).text()).toBe("canvas_amba_outdated");
    expect(w!.html()).not.toContain("canvas_amba_failed");
    expect([t.shell.activeRef.value?.cell.text, t.shell.activeValue.value]).toEqual(["12", "=FOO(2)"]);
  });

  it("the active cell's name for a screen reader carries the label of every kind, and no more", async () => {
    const t = await open(null);
    const name = () => w!.find(".canvas-overlay textarea").attributes("aria-label");
    const said: Array<string | undefined> = [];
    for (const row of [2, 3, 4, 5]) {
      await t.select(row, 0);
      said.push(name());
    }
    expect(said).toEqual(["A3, canvas_amba_computed", "A4, canvas_amba_failed", "A5, canvas_amba_outdated", "A6"]);
  });
});
