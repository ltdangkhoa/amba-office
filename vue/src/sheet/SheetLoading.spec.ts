// The veil while a sheet opens, the open's error, and the still-reading pill.
import { describe, expect, it } from "vitest";
import { mount } from "@vue/test-utils";
import SheetLoading from "./SheetLoading.vue";

const text = (key: string, params?: Record<string, string | number>) => [key, ...Object.values(params ?? {})].join(" ");

describe("SheetLoading", () => {
  it("shows the veil while opening, and not the still-reading pill under it", () => {
    const w = mount(SheetLoading, { props: { opening: true, reading: true, error: null, text } });
    expect(w.find('[data-testid="canvas-sheet-loading"]').attributes("role")).toBe("status");
    expect(w.find('[data-testid="canvas-sheet-reading"]').exists()).toBe(false);
  });

  it("shows the still-reading pill with its tip once the head is shown", () => {
    const w = mount(SheetLoading, { props: { opening: false, reading: true, error: null, text } });
    expect(w.find('[data-testid="canvas-sheet-loading"]').exists()).toBe(false);
    expect(w.find('[data-testid="canvas-sheet-reading"]').exists()).toBe(true);
    expect(w.find('[data-testid="canvas-sheet-reading-help"]').exists()).toBe(true);
  });

  it("shows the error, and nothing when idle", () => {
    expect(mount(SheetLoading, { props: { opening: false, reading: false, error: "bad", text } }).text()).toContain("bad");
    expect(mount(SheetLoading, { props: { opening: false, reading: false, error: null, text } }).text()).toBe("");
  });
});
