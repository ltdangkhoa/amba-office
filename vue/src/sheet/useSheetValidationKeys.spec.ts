// `useSheetValidation` by its keys and its check (Alt+↓, arrow keys, Enter, Esc, and typed values
// against `errorStyle`), without a grid. `ValidationDropdown` and the dialog have their own specs.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { flushPromises, mount } from "@vue/test-utils";
import type { SpreadsheetValidationList } from "amba-office-render";
import { computed, defineComponent, h, nextTick, ref } from "vue";
import type { ConfirmAnswer, ConfirmQuestion } from "../grid-controls/confirm";
import { useSheetValidation } from "./useSheetValidation";

// The test setup may have loaded the dialog already: read again, with the mock.
const api = vi.hoisted(() => (vi.resetModules(), { read: vi.fn(), ask: vi.fn() }));
vi.mock("../grid-controls/confirm", () => ({ askConfirm: api.ask }));

const rule = (over: Partial<SpreadsheetValidationList> = {}): SpreadsheetValidationList => ({
  items: ["Đỏ", "Xanh", "Vàng"],
  truncated: false,
  allowBlank: true,
  showErrorMessage: true,
  errorStyle: "stop",
  errorTitle: null,
  error: null,
  ...over,
});

function setup(ruleValue: SpreadsheetValidationList | null = rule(), answer: ConfirmAnswer = "confirm") {
  api.read.mockResolvedValue(ruleValue);
  const written: string[] = [];
  const notes: Array<[string, string]> = [];
  api.ask.mockImplementation(async (q: ConfirmQuestion) => (notes.push([q.message, q.kind]), answer));
  const active = ref({ row: 2, col: 1 });
  const version = ref("v1");
  let draft = "";
  const shell = {
    host: { edit: { readValidationList: api.read }, file: { has: () => true, key: () => "f1" }, locale: () => "vi", text: (key: string) => (key === "canvas_validation_default" ? "default" : key) },
    grid: { layout: computed(() => ({ fileVersion: version.value })), cellAt: () => ({ cell: { text: "Xanh", value: { kind: "text", value: "Xanh" } } }) },
    sel: { active },
    editor: { editable: ref(true), open: (v: string) => ((draft = v), true), commit: async () => (written.push(draft), true) },
    currentSheet: ref({ name: "S" }),
    showNotice: () => {},
  };
  let v!: ReturnType<typeof useSheetValidation>;
  mount(
    defineComponent({
      setup() {
        v = useSheetValidation(shell as never);
        return () => h("div");
      },
    }),
  );
  const key = (k: string, mods: Partial<KeyboardEventInit> = {}) => {
    const e = new KeyboardEvent("keydown", { key: k, cancelable: true, ...mods });
    return { handled: v.handleKey(e), e };
  };
  return { v, written, notes, active, version, key };
}

describe("useSheetValidation", () => {
  beforeEach(() => {
    api.read.mockReset();
    api.ask.mockReset();
  });

  it("reads the selected cell's rule (0-based) and offers the list", async () => {
    const { v } = setup();
    await flushPromises();
    expect(api.read).toHaveBeenCalledWith("S", 2, 1, "vi");
    expect(v.hasList.value).toBe(true);
  });

  it("shows formatted source values and writes the underlying one on pick", async () => {
    const { v, written, key } = setup(rule({ items: ["05/01/2026", "1.200,50"], values: ["46027", "1200.5"] }));
    await flushPromises();
    key("ArrowDown", { altKey: true });
    key("ArrowDown");
    expect(v.index.value).toBe(1);
    key("Enter");
    await flushPromises();
    expect(written).toEqual(["1200.5"]);
    // Typing either the shown text or the underlying value is inside the list.
    expect(await v.allows("S", 2, 1, "46027")).toBe(true);
    expect(await v.allows("S", 2, 1, "05/01/2026")).toBe(true);
  });

  it("offers nothing for a cell without a rule", async () => {
    const { v, key } = setup(null);
    await flushPromises();
    expect(v.hasList.value).toBe(false);
    expect(key("ArrowDown", { altKey: true }).handled).toBe(false);
  });

  it("Alt+↓ opens on the value in place; arrows move, Enter picks, Esc closes", async () => {
    const { v, written, key } = setup();
    await flushPromises();
    expect(key("ArrowDown").handled).toBe(false);
    expect(key("ArrowDown", { altKey: true }).handled).toBe(true);
    expect(v.open.value).toBe(true);
    expect(v.index.value).toBe(1);
    key("ArrowDown");
    key("ArrowDown");
    expect(v.index.value).toBe(2);
    key("ArrowUp");
    expect(v.index.value).toBe(1);
    key("Home");
    expect(v.index.value).toBe(0);
    expect(key("Enter").handled).toBe(true);
    await flushPromises();
    expect(written).toEqual(["Đỏ"]);
    expect(v.open.value).toBe(false);
    key("ArrowDown", { altKey: true });
    expect(key("Escape").handled).toBe(true);
    expect(v.open.value).toBe(false);
    expect(written).toHaveLength(1);
  });

  it("typing closes the list and goes on to the grid", async () => {
    const { v, key } = setup();
    await flushPromises();
    key("ArrowDown", { altKey: true });
    expect(key("a").handled).toBe(false);
    expect(v.open.value).toBe(false);
  });

  it("closes when the selection moves", async () => {
    const { v, active, key } = setup();
    await flushPromises();
    key("ArrowDown", { altKey: true });
    active.value = { row: 3, col: 1 };
    await nextTick();
    expect(v.open.value).toBe(false);
  });

  it("stays open when the selection is set again to the same cell", async () => {
    const { v, active, key } = setup();
    await flushPromises();
    key("ArrowDown", { altKey: true });
    active.value = { row: 2, col: 1 };
    await nextTick();
    await flushPromises();
    expect(v.open.value).toBe(true);
  });

  it("stop: a value outside the list is refused with the rule's text, a listed one is allowed", async () => {
    const { v, notes } = setup(rule({ error: "Chọn trong danh sách" }));
    await flushPromises();
    expect(await v.allows("S", 2, 1, "Tím")).toBe(false);
    expect(notes).toEqual([["Chọn trong danh sách", "alert"]]);
    expect(await v.allows("S", 2, 1, "xanh")).toBe(true);
    expect(await v.allows("S", 2, 1, "")).toBe(true);
    expect(await v.allows("S", 2, 1, "=A1")).toBe(true);
  });

  it("stop without its own text uses the default message", async () => {
    const { v, notes } = setup();
    await flushPromises();
    expect(await v.allows("S", 2, 1, "Tím")).toBe(false);
    expect(notes).toEqual([["default", "alert"]]);
  });

  it("warning and information allow the value; no error message accepts anything", async () => {
    const warn = setup(rule({ errorStyle: "warning" }));
    await flushPromises();
    expect(await warn.v.allows("S", 2, 1, "Tím")).toBe(true);
    expect(warn.notes).toEqual([["default\ncanvas_validation_continue", "confirm"]]);
    const info = setup(rule({ errorStyle: "information" }));
    await flushPromises();
    expect(await info.v.allows("S", 2, 1, "Tím")).toBe(true);
    expect(info.notes).toEqual([["default", "confirm"]]);
    const quiet = setup(rule({ showErrorMessage: false }));
    await flushPromises();
    expect(await quiet.v.allows("S", 2, 1, "Tím")).toBe(true);
    expect(quiet.notes).toEqual([]);
  });

  it("reads a rule once per file version", async () => {
    const { v, version } = setup();
    await flushPromises();
    await v.allows("S", 2, 1, "Tím");
    expect(api.read).toHaveBeenCalledTimes(1);
    version.value = "v2";
    await flushPromises();
    expect(api.read).toHaveBeenCalledTimes(2);
  });
});
