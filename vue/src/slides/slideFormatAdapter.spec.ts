import { mount } from "@vue/test-utils";
import { describe, expect, it } from "vitest";
import { OfficeFormatBar } from "../format-bar";
import type { SlideFormatReadout } from "./types";
import { patched, slideAction, slideControls, slideKey, stepSize } from "./slideFormatAdapter";
import { tabAction } from "./slideTyping";

const t = (k: string) => k;
const base: SlideFormatReadout = { bold: false, italic: false, underline: false, strike: false, size: 18, color: null, font: "Calibri", align: "left", bullet: false, level: 0 };

describe("slide format adapter", () => {
  it("shows the readout in the buttons and mixed as off", () => {
    const c = slideControls({ ...base, bold: true, italic: null, align: "center", bullet: true }, t, "⌘");
    const by = (id: string) => c.find((x) => x.id === id) as { active?: boolean; value?: string };
    expect(by("bold").active).toBe(true);
    expect(by("italic").active).toBe(false);
    expect(by("align:center").active).toBe(true);
    expect(by("align:left").active).toBe(false);
    expect(by("bullets").active).toBe(true);
    expect(by("size").value).toBe("18");
    expect(slideControls({ ...base, size: null }, t, "⌘").find((x) => x.id === "size")).toMatchObject({ value: "" });
  });

  it("maps controls to changes", () => {
    expect(slideAction("bold", undefined, base)).toEqual({ bold: true });
    expect(slideAction("bold", undefined, { ...base, bold: true })).toEqual({ bold: false });
    expect(slideAction("bold", undefined, { ...base, bold: null })).toEqual({ bold: true });
    expect(slideAction("size", "40", base)).toEqual({ size: 4000 });
    expect(slideAction("size", "12,5", base)).toEqual({ size: 1250 });
    expect(slideAction("size", "0", base)).toBeNull();
    expect(slideAction("size", "abc", base)).toBeNull();
    expect(slideAction("fontColor", "FF0000", base)).toEqual({ color: "FF0000" });
    expect(slideAction("align:center", undefined, base)).toEqual({ align: "center" });
    expect(slideAction("bullets", undefined, base)).toEqual({ bullet: true });
    expect(slideAction("indentMore", undefined, base)).toEqual({ level: 1 });
    expect(slideAction("indentLess", undefined, base)).toBeNull();
    expect(slideAction("indentMore", undefined, { ...base, level: 8 })).toBeNull();
    expect(slideAction("sizeUp", undefined, base)).toEqual({ size: 2000 });
    expect(slideAction("font", " Arial ", base)).toEqual({ font: "Arial" });
    expect(slideAction("font", `${"a".repeat(63)}😀`, base)).toEqual({ font: "a".repeat(63) });
  });

  it("names the key of Indent less in the system's own way", () => {
    const less = (mod: string) => slideControls(base, t, mod).find((c) => c.id === "indentLess");
    expect(less("⌘")).toMatchObject({ shortcut: "⇧⇥" });
    expect(less("Ctrl+")).toMatchObject({ shortcut: "Shift+Tab" });
  });

  it("offers in the font colour menu only what changes the text: colours, not Automatic", async () => {
    const bar = mount(OfficeFormatBar, { props: { controls: slideControls(base, t, "⌘"), label: "Format" }, attachTo: document.body });
    await bar.find("[data-testid='fb-fontColor']").trigger("click");
    const picks = bar.findAll("[data-testid='fb-pop-fontColor'] button").map((b) => b.attributes("data-testid")!.replace("fb-color-", ""));
    expect(picks.length).toBeGreaterThan(10);
    for (const c of picks) expect(slideAction("fontColor", c, base), c).toEqual({ color: c });
    bar.unmount();
  });

  it("steps the size along PowerPoint's ladder", () => {
    expect(stepSize(18, 1)).toBe(20);
    expect(stepSize(18, -1)).toBe(16);
    expect(stepSize(19, 1)).toBe(20);
    expect(stepSize(10, -1)).toBe(9);
    expect(stepSize(96, 1)).toBe(104);
    expect(stepSize(1, -1)).toBe(1);
  });

  it("patches the readout at once", () => {
    expect(patched(base, { bold: true, size: 4000, align: "right" })).toMatchObject({ bold: true, size: 40, align: "right" });
    expect(patched(null, { bold: true })).toBeNull();
  });

  it("offers the theme's heading and body fonts first and merges them when they are one family", () => {
    const f = { ...base, font: "Georgia", themeFont: "major" as const, themeMajor: "Georgia", themeMinor: "Calibri" };
    const opts = (r: SlideFormatReadout | null) => (slideControls(r, t, "⌘").find((x) => x.id === "font") as { options: Array<{ value: string; label: string }> }).options;
    expect(opts(f).slice(0, 3)).toEqual([
      { value: "Georgia", label: "Georgia (slides_fmt_font_heading)" },
      { value: "Calibri", label: "Calibri (slides_fmt_font_body)" },
      { value: "Calibri Light", label: "Calibri Light" },
    ]);
    expect(opts({ ...f, themeMinor: "Georgia" })[0]).toEqual({ value: "Georgia", label: "Georgia (slides_fmt_font_heading) · slides_fmt_font_body" });
    expect(opts(null)[0].value).toBe("Calibri");
    expect(slideAction("font", "Georgia", f)).toEqual({ font: "Georgia" });
  });

  it("Tab deepens the level at the paragraph start only; Shift+Tab always goes up", () => {
    expect(tabAction(false, 0, 0)).toBe("deeper");
    expect(tabAction(false, 3, 3)).toBe("tab");
    expect(tabAction(false, 0, 4)).toBe("tab");
    expect(tabAction(true, 0, 0)).toBe("shallower");
    expect(tabAction(true, 5, 5)).toBe("shallower");
  });

  it("reads the shortcuts", () => {
    const key = (k: string, extra: Partial<KeyboardEventInit> = {}) => slideKey(new KeyboardEvent("keydown", { key: k, metaKey: true, ...extra }));
    expect(key("b")).toBe("bold");
    expect(key("I")).toBe("italic");
    expect(key("u")).toBe("underline");
    expect(key("]")).toBe("sizeUp");
    expect(key("[")).toBe("sizeDown");
    expect(key("z")).toBeNull();
    expect(key("b", { shiftKey: true })).toBeNull();
    expect(slideKey(new KeyboardEvent("keydown", { key: "b" }))).toBeNull();
  });
});
