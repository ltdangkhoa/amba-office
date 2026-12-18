// "More number formats": the user types a format code, sees the active cell under it, and
// applies it with Enter or the button; a code the host refuses shows why and is not applied.
import { afterEach, describe, expect, it, vi } from "vitest";
import { defineComponent, h } from "vue";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { en, provideOfficeI18n, vi as viStrings } from "../i18n";
import NumberFormatDialog from "./NumberFormatDialog.vue";
import type { NumberFormatProblem } from "./gridControls";

// The host's check (amba-office-render's `numberCodeProblem` has these rules).
const codeProblem = (c: string): NumberFormatProblem | null => (!c.trim() ? "empty" : (c.replace(/\\./g, "").match(/"/g) ?? []).length % 2 ? "quote" : null);

let w: VueWrapper | null = null;
afterEach(() => {
  w?.unmount();
  w = null;
  vi.useRealTimers();
});

async function mountDialog(preview = vi.fn(async (code: string) => ({ text: `<${code}>`, sample: false }))) {
  vi.useFakeTimers();
  w = mount(NumberFormatDialog, { props: { initial: "General", preview, codeProblem }, attachTo: document.body });
  await vi.advanceTimersByTimeAsync(100);
  return { preview };
}
const type = async (text: string) => {
  await w!.find("[data-testid='canvas-numfmt-input']").setValue(text);
  await vi.advanceTimersByTimeAsync(100);
  await flushPromises();
};

describe("NumberFormatDialog", () => {
  it("starts on the cell's current code, focused, and previews each typed code", async () => {
    const { preview } = await mountDialog();
    const input = w!.find("[data-testid='canvas-numfmt-input']").element as HTMLInputElement;
    expect(input.value).toBe("General");
    expect(document.activeElement).toBe(input);
    expect(w!.find("[data-testid='canvas-numfmt-text']").text()).toBe("<General>");
    await type("#,##0.00");
    expect(preview).toHaveBeenLastCalledWith("#,##0.00");
    expect(w!.find("[data-testid='canvas-numfmt-text']").text()).toBe("<#,##0.00>");
    expect(w!.find("[data-testid='canvas-numfmt-preview']").text()).toContain(en.number_format_cell);
    expect(w!.find("[data-testid='canvas-numfmt-help']").exists()).toBe(true);
  });

  it("says when the preview is a sample because the cell is empty", async () => {
    await mountDialog(vi.fn(async () => ({ text: "1,234,568", sample: true })));
    expect(w!.find("[data-testid='canvas-numfmt-preview']").text()).toContain(en.number_format_sample);
  });

  it("applies the code with Enter or the button, and Esc / Cancel close without applying", async () => {
    await mountDialog();
    await type('#,##0 "₫"');
    await w!.find("[data-testid='canvas-numfmt-input']").trigger("keydown", { key: "Enter" });
    expect(w!.emitted("apply")).toEqual([['#,##0 "₫"']]);
    await w!.find("[data-testid='canvas-numfmt-ok']").trigger("click");
    expect(w!.emitted("apply")).toHaveLength(2);
    await w!.find("[data-testid='canvas-numfmt-input']").trigger("keydown", { key: "Escape" });
    await w!.find("[data-testid='canvas-numfmt-cancel']").trigger("click");
    expect(w!.emitted("cancel")).toHaveLength(2);
  });

  it("explains an unusable code and does not apply it", async () => {
    const { preview } = await mountDialog();
    preview.mockClear();
    await type('#,##0 "đ');
    const box = w!.find("[data-testid='canvas-numfmt-preview']");
    expect(box.text()).toBe(en.number_format_quote);
    expect(box.classes()).toContain("bad");
    expect((w!.find("[data-testid='canvas-numfmt-ok']").element as HTMLButtonElement).disabled).toBe(true);
    await w!.find("[data-testid='canvas-numfmt-input']").trigger("keydown", { key: "Enter" });
    await type("");
    expect(w!.find("[data-testid='canvas-numfmt-preview']").text()).toBe(en.number_format_empty);
    expect(w!.emitted("apply")).toBeUndefined();
    expect(preview).not.toHaveBeenCalled();
  });

  it("speaks Vietnamese when the host provides vi", async () => {
    vi.useFakeTimers();
    w = mount(
      defineComponent({
        setup() {
          provideOfficeI18n("vi");
          return () => h(NumberFormatDialog, { initial: "", preview: async () => null, codeProblem });
        },
      }),
      { attachTo: document.body },
    );
    await vi.advanceTimersByTimeAsync(100);
    expect(w.get("[data-testid='canvas-numfmt-dialog']").attributes("aria-label")).toBe(viStrings.number_format_title);
    expect(w.get("[data-testid='canvas-numfmt-preview']").text()).toBe(viStrings.number_format_empty);
    expect(w.get("[data-testid='canvas-numfmt-ok']").text()).toBe("OK");
    expect(w.get("[data-testid='canvas-numfmt-cancel']").text()).toBe("Hủy");
  });
});
