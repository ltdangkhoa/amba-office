// The Insert / Delete cells dialog over a fake host port: the title by action, the options'
// labels from their amba-office-render keys, the checked option focused, a pick written back,
// Enter / OK confirming, Esc / Cancel cancelling, `done`, and vi strings.
import { describe, expect, it, vi } from "vitest";
import { defineComponent, h, nextTick, ref } from "vue";
import { mount } from "@vue/test-utils";
import { provideOfficeI18n } from "../i18n";
import StructureDialog from "./StructureDialog.vue";
import type { StructureAction, StructureChoice, StructureDialogOption, StructureDialogPort, StructureDialogState } from "./gridControls";

const INSERT: StructureDialogOption[] = [
  { choice: "shift-right", labelKey: "canvas_structure_shift_right" },
  { choice: "shift-down", labelKey: "canvas_structure_shift_down" },
  { choice: "rows", labelKey: "canvas_structure_entire_row" },
  { choice: "cols", labelKey: "canvas_structure_entire_col" },
];
const DELETE: StructureDialogOption[] = [
  { choice: "shift-left", labelKey: "canvas_structure_shift_left" },
  { choice: "shift-up", labelKey: "canvas_structure_shift_up" },
  { choice: "rows", labelKey: "canvas_structure_entire_row" },
  { choice: "cols", labelKey: "canvas_structure_entire_col" },
];

function port(action: StructureAction = "insert", choice: StructureChoice = "shift-down") {
  const p: StructureDialogPort = {
    dialog: ref<StructureDialogState | null>({ action, choice }),
    dialogOptions: ref(action === "insert" ? INSERT : DELETE),
    confirm: vi.fn(async () => {}),
    cancel: vi.fn(),
  };
  return p;
}

const labels = (w: ReturnType<typeof mount>) => w.findAll("label").map((l) => l.text());

describe("StructureDialog", () => {
  it("names the action, lists the options in order and focuses the checked one", async () => {
    const p = port();
    const w = mount(StructureDialog, { props: { structure: p }, attachTo: document.body });
    await nextTick();
    await nextTick();
    const dlg = w.get('[data-testid="canvas-structure-dialog"]');
    expect(dlg.attributes("aria-label")).toBe("Insert");
    expect(dlg.classes()).toContain("canvas-structure-dialog");
    expect(labels(w)).toEqual(["Shift cells right", "Shift cells down", "Entire row", "Entire column"]);
    expect(document.activeElement).toBe(w.get('[data-testid="canvas-structure-shift-down"]').element);
    expect(w.find('[data-testid="canvas-structure-help"]').exists()).toBe(true);
    w.unmount();

    const d = mount(StructureDialog, { props: { structure: port("delete", "shift-up") }, attachTo: document.body });
    expect(d.get('[data-testid="canvas-structure-dialog"]').attributes("aria-label")).toBe("Delete");
    expect(labels(d)).toEqual(["Shift cells left", "Shift cells up", "Entire row", "Entire column"]);
    d.unmount();
  });

  it("writes a pick into the host's dialog; OK and Enter confirm, with done", async () => {
    const p = port();
    const w = mount(StructureDialog, { props: { structure: p }, attachTo: document.body });
    await w.get('[data-testid="canvas-structure-cols"]').setValue(true);
    expect(p.dialog.value?.choice).toBe("cols");
    await w.get('[data-testid="canvas-structure-ok"]').trigger("click");
    expect(p.confirm).toHaveBeenCalledTimes(1);
    await w.get('[data-testid="canvas-structure-rows"]').trigger("keydown", { key: "Enter" });
    expect(p.confirm).toHaveBeenCalledTimes(2);
    expect(w.emitted("done")).toHaveLength(2);
    expect(p.cancel).not.toHaveBeenCalled();
    w.unmount();
  });

  it("Esc and Cancel cancel, with done; keys stay in the dialog", async () => {
    const p = port();
    const outer = vi.fn();
    document.addEventListener("keydown", outer);
    const w = mount(StructureDialog, { props: { structure: p }, attachTo: document.body });
    await w.get('[data-testid="canvas-structure-dialog"]').trigger("keydown", { key: "Escape" });
    const cancel = w.findAll("button").find((b) => b.text() === "Cancel")!;
    await cancel.trigger("click");
    expect(p.cancel).toHaveBeenCalledTimes(2);
    expect(p.confirm).not.toHaveBeenCalled();
    expect(w.emitted("done")).toHaveLength(2);
    expect(outer).not.toHaveBeenCalled();
    document.removeEventListener("keydown", outer);
    w.unmount();
  });

  it("speaks Vietnamese when the host provides vi", () => {
    const w = mount(
      defineComponent({
        setup() {
          provideOfficeI18n("vi");
          return () => h(StructureDialog, { structure: port("delete", "rows") });
        },
      }),
    );
    expect(w.get('[data-testid="canvas-structure-dialog"]').attributes("aria-label")).toBe("Xóa");
    expect(labels(w)).toEqual(["Dời ô sang trái", "Dời ô lên trên", "Cả hàng", "Cả cột"]);
    expect(w.get('[data-testid="canvas-structure-ok"]').text()).toBe("OK");
  });
});
