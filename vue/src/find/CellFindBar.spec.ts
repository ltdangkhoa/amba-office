// The find bar and its replace row over fake host ports: the count, ↑ ↓ ✕, the replace toggle,
// the replace buttons off until there is a query or while the file cannot be written, the options
// as v-model, the status and total lines, the keys in the replacement box, and vi strings.
import { describe, expect, it, vi } from "vitest";
import { computed, defineComponent, h, nextTick, ref } from "vue";
import { mount } from "@vue/test-utils";
import { provideOfficeI18n } from "../i18n";
import CellFindBar from "./CellFindBar.vue";
import CellReplaceBar from "./CellReplaceBar.vue";
import type { CellFindPort, CellReplacePort, ReplaceLookIn, ReplaceWithin } from "./cellFind";

function findPort() {
  const query = ref("");
  const matches = ref<unknown[]>([]);
  const index = ref(-1);
  const f: CellFindPort = {
    query,
    matches,
    index,
    total: computed(() => String(matches.value.length)),
    input: ref<HTMLInputElement | null>(null),
    onKey: vi.fn(),
    next: vi.fn(),
    prev: vi.fn(),
    close: vi.fn(),
  };
  return { f, query, matches, index };
}

function replacePort() {
  const open = ref(false);
  const status = ref("");
  const writable = ref(true);
  const r: CellReplacePort = {
    open,
    show: vi.fn(() => (open.value = true)),
    close: vi.fn(() => (open.value = false)),
    replacement: ref(""),
    matchCase: ref(false),
    entireCell: ref(false),
    lookIn: ref<ReplaceLookIn>("formulas"),
    within: ref<ReplaceWithin>("sheet"),
    status,
    total: ref(3),
    input: ref<HTMLInputElement | null>(null),
    replaceOne: vi.fn(),
    replaceAll: vi.fn(),
    onKey: vi.fn((e: KeyboardEvent, focusGrid: () => void) => {
      if (e.key === "Escape") focusGrid();
    }),
    canEdit: () => writable.value,
  };
  return { r, open, status, writable };
}

describe("CellFindBar", () => {
  it("shows the count, jumps, closes and toggles the replace row", async () => {
    const { f, query, matches, index } = findPort();
    const { r } = replacePort();
    const w = mount(CellFindBar, { props: { find: f, replace: r, editable: true }, attachTo: document.body });
    expect(f.input.value).toBe(w.get("[data-testid='canvas-find']").element);
    expect(w.find("[data-testid='canvas-find-count']").exists()).toBe(false);
    await w.get("[data-testid='canvas-find']").setValue("doanh");
    expect(query.value).toBe("doanh");
    expect(w.get("[data-testid='canvas-find-count']").text()).toBe("No match");
    matches.value = [1, 2, 3];
    await nextTick();
    expect(w.get("[data-testid='canvas-find-count']").text()).toBe("–/3");
    index.value = 1;
    await nextTick();
    expect(w.get("[data-testid='canvas-find-count']").text()).toBe("2/3");
    await w.get("[data-testid='canvas-find']").trigger("keydown", { key: "Enter" });
    expect(f.onKey).toHaveBeenCalled();
    await w.get("[data-testid='canvas-find-next']").trigger("click");
    await w.get("[data-testid='canvas-find-prev']").trigger("click");
    await w.get("[data-testid='canvas-find-close']").trigger("click");
    expect([f.next, f.prev, f.close].map((fn) => (fn as ReturnType<typeof vi.fn>).mock.calls.length)).toEqual([1, 1, 1]);
    const toggle = w.get("[data-testid='canvas-replace-toggle']");
    expect(toggle.attributes("aria-pressed")).toBe("false");
    await toggle.trigger("click");
    expect(r.show).toHaveBeenCalled();
    expect(toggle.attributes("aria-pressed")).toBe("true");
    expect(toggle.classes()).toContain("on");
    await toggle.trigger("click");
    expect(r.close).toHaveBeenCalled();
    w.unmount();
  });

  it("has no replace toggle when the file is not editable", () => {
    const { f } = findPort();
    const { r } = replacePort();
    const w = mount(CellFindBar, { props: { find: f, replace: r, editable: false } });
    expect(w.find("[data-testid='canvas-replace-toggle']").exists()).toBe(false);
  });

  it("speaks the provided locale", () => {
    const { f } = findPort();
    const Root = defineComponent({
      setup() {
        provideOfficeI18n("vi");
        return () => h(CellFindBar, { find: f, editable: false });
      },
    });
    const w = mount(Root);
    expect(w.get("[data-testid='canvas-find']").attributes("placeholder")).toBe("Tìm ô…");
    expect(w.get("[data-testid='canvas-find-next']").attributes("aria-label")).toBe("Kết quả sau");
  });
});

describe("CellReplaceBar", () => {
  it("keeps the buttons off until there is a query and while the file cannot be written", async () => {
    const { f, query } = findPort();
    const { r, writable } = replacePort();
    const w = mount(CellReplaceBar, { props: { replace: r, find: f } });
    expect(w.get("[data-testid='canvas-replace-one']").attributes("disabled")).toBeDefined();
    expect(w.get("[data-testid='canvas-replace-all']").attributes("disabled")).toBeDefined();
    expect(w.find("[data-testid='canvas-replace-total']").exists()).toBe(false);
    query.value = "doanh";
    await nextTick();
    expect(w.get("[data-testid='canvas-replace-all']").attributes("disabled")).toBeUndefined();
    expect(w.get("[data-testid='canvas-replace-total']").text()).toBe("3 matching cells");
    await w.get("[data-testid='canvas-replace-one']").trigger("click");
    await w.get("[data-testid='canvas-replace-all']").trigger("click");
    expect(r.replaceOne).toHaveBeenCalledTimes(1);
    expect(r.replaceAll).toHaveBeenCalledTimes(1);
    writable.value = false;
    query.value = "doanh ";
    await nextTick();
    expect(w.get("[data-testid='canvas-replace-all']").attributes("disabled")).toBeDefined();
  });

  it("binds the replacement and the options, and shows the status", async () => {
    const { f, query } = findPort();
    const { r, status } = replacePort();
    query.value = "x";
    const w = mount(CellReplaceBar, { props: { replace: r, find: f } });
    expect(r.input.value).toBe(w.get("[data-testid='canvas-replace-input']").element);
    await w.get("[data-testid='canvas-replace-input']").setValue("DT");
    await w.get("[data-testid='canvas-replace-case']").setValue(true);
    await w.get("[data-testid='canvas-replace-entire']").setValue(true);
    await w.get("[data-testid='canvas-replace-lookin']").setValue("values");
    await w.get("[data-testid='canvas-replace-within']").setValue("workbook");
    expect([r.replacement.value, r.matchCase.value, r.entireCell.value, r.lookIn.value, r.within.value]).toEqual(["DT", true, true, "values", "workbook"]);
    status.value = "Replaced 3 cells";
    await nextTick();
    expect(w.get("[data-testid='canvas-replace-status']").text()).toBe("Replaced 3 cells");
    expect(w.find("[data-testid='canvas-replace-total']").exists()).toBe(false);
  });

  it("hands the keys to the host and reports done on Esc and on ✕", async () => {
    const { f } = findPort();
    const { r } = replacePort();
    const w = mount(CellReplaceBar, { props: { replace: r, find: f } });
    await w.get("[data-testid='canvas-replace-input']").trigger("keydown", { key: "Enter", shiftKey: true });
    expect(r.onKey).toHaveBeenCalledTimes(1);
    expect(w.emitted("done")).toBeUndefined();
    await w.get("[data-testid='canvas-replace-input']").trigger("keydown", { key: "Escape" });
    expect(w.emitted("done")).toHaveLength(1);
    await w.get("[data-testid='canvas-replace-close']").trigger("click");
    expect(r.close).toHaveBeenCalled();
    expect(w.emitted("done")).toHaveLength(2);
  });

  it("selects the find box's query when it opens", async () => {
    const { f } = findPort();
    const { r } = replacePort();
    const input = document.createElement("input");
    const select = vi.spyOn(input, "select");
    f.input.value = input;
    mount(CellReplaceBar, { props: { replace: r, find: f } });
    await nextTick();
    await nextTick();
    expect(select).toHaveBeenCalled();
  });
});
