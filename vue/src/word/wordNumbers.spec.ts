// The sizes in the Word bar and dialogs are shown and read with the person's signs, when the host gives a locale.
import { flushPromises, mount } from "@vue/test-utils";
import { NUMBERS_VI_VN, type OfficeLocale } from "amba-office-render";
import { describe, expect, it, vi } from "vitest";
import { defineComponent, h, ref, type Component, type FunctionalComponent } from "vue";
import { provideWordPort, type WordPort } from "./index";
import { cmToTwips } from "./paragraphIndent";
import type { DocxRunFormat } from "./types";
import { useWordFormat, type WordFormatOptions } from "./useWordFormat";
import { wordAction } from "./wordFormatAdapter";
import WordPageSetupDialog from "./WordPageSetupDialog.vue";
import WordParagraphDialog from "./WordParagraphDialog.vue";
import WordTableSizeDialog from "./WordTableSizeDialog.vue";

const Slot: FunctionalComponent = (_, { slots }) => h("div", slots.default?.());
const ENGLISH_WITH_COMMA: OfficeLocale = { language: "en", numbers: NUMBERS_VI_VN };

function show(dialog: Component, props: object, locale?: OfficeLocale) {
  const port = {
    t: (key: string) => key,
    ...(locale === undefined ? {} : { locale: () => locale }),
    dialog: { Dialog: Slot, DialogContent: Slot, DialogTitle: Slot, DialogDescription: Slot },
  } as unknown as WordPort;
  const w = mount(defineComponent({ setup: () => (provideWordPort(port), () => h(dialog, props)) }));
  const field = (id: string) => w.get<HTMLInputElement>(`[data-testid='${id}']`);
  return {
    w,
    text: (id: string) => field(id).element.value,
    type: (id: string, text: string) => field(id).setValue(text),
    kind: (id: string) => [field(id).attributes("type"), field(id).attributes("inputmode")],
    marked: (id: string) => field(id).attributes("aria-invalid") === "true",
    apply: async (id: string) => {
      const button = field(id) as unknown as { element: HTMLButtonElement; trigger(e: string): Promise<void> };
      if (button.element.disabled) return false;
      await button.trigger("click");
      await flushPromises();
      return true;
    },
  };
}

function pageSetup(locale?: OfficeLocale) {
  const apply = vi.fn(async (_: { size: unknown; marginsMm: Record<string, number> }) => {});
  const readout = ref({ sections: 1, section: 1, page: { size: "custom", w_mm: 182.5, h_mm: 257, orientation: "portrait", margins_mm: { top: 25.4, right: 20, bottom: 25.4, left: 30 } } });
  return { ...show(WordPageSetupDialog, { page: { readout, dialogOpen: ref(true), closeDialog: () => {}, apply } }, locale), saved: () => apply.mock.lastCall?.[0] };
}

describe("page setup", () => {
  it.each<[string, OfficeLocale, string[], string, number]>([
    ["a decimal comma", "vi", ["182,5", "25,4"], "12,75", 12.75],
    ["a decimal comma on an English page", ENGLISH_WITH_COMMA, ["182,5", "25,4"], "12,75", 12.75],
    ["a decimal point", "en", ["182.5", "25.4"], "12.75", 12.75],
  ])("%s", async (_name, locale, shown, typed, value) => {
    const t = pageSetup(locale);
    expect([t.text("word-page-w"), t.text("word-page-margin-top")]).toEqual(shown);
    expect(t.kind("word-page-w")).toEqual([undefined, "decimal"]);
    await t.type("word-page-margin-left", typed);
    expect(await t.apply("word-page-apply")).toBe(true);
    expect(t.saved()).toMatchObject({ size: { custom: { wMm: 182.5, hMm: 257 } }, marginsMm: { top: 25.4, left: value } });
  });

  it("marks what is no number or too small, and writes nothing until it is one", async () => {
    const t = pageSetup("en");
    for (const [id, text] of [["word-page-margin-left", "2,5"], ["word-page-margin-left", ""], ["word-page-margin-left", "-1"], ["word-page-w", "3"]]) {
      await t.type(id, text);
      expect([t.marked(id), await t.apply("word-page-apply")], text).toEqual([true, false]);
      await t.type(id, "30");
      expect(t.marked(id)).toBe(false);
    }
  });

  it("a preset fills the fields, also over a text that is no number", async () => {
    const t = pageSetup("vi");
    await t.type("word-page-margin-top", "x");
    await t.w.get("[data-testid='word-page-preset']").setValue("narrow");
    expect([t.text("word-page-margin-top"), t.marked("word-page-margin-top")]).toEqual(["12,7", false]);
  });

  it("without a locale the fields are the browser's number fields", async () => {
    const t = pageSetup();
    expect([t.text("word-page-w"), ...t.kind("word-page-w")]).toEqual(["182.5", "number", undefined]);
    expect(t.w.get("[data-testid='word-page-w']").attributes()).toMatchObject({ min: "25", step: "0.1" });
    await t.type("word-page-margin-left", "12.75");
    await t.apply("word-page-apply");
    expect(t.saved()?.marginsMm.left).toBe(12.75);
  });
});

it("the width of a column", async () => {
  const sizeDialog = ref<object | null>(null);
  const applySize = vi.fn(async () => {});
  const t = show(WordTableSizeDialog, { table: { sizeDialog, closeSize: () => {}, applySize } }, "vi");
  sizeDialog.value = { kind: "col", target: { table: 0, grid: [cmToTwips(4.25)], colRange: { col: 0, cols: 1 }, rowRange: { row: 0, rows: 1 } } };
  await flushPromises();
  expect(t.text("word-table-size-value")).toBe("4,25");
  await t.type("word-table-size-value", "0,1");
  expect([t.marked("word-table-size-value"), await t.apply("word-table-size-apply")]).toEqual([true, false]);
  await t.type("word-table-size-value", "2,5");
  expect([t.marked("word-table-size-value"), await t.apply("word-table-size-apply")]).toEqual([false, true]);
  expect(applySize).toHaveBeenCalledWith(expect.objectContaining({ kind: "setColumnWidth", width: cmToTwips(2.5) }));
});

it("the indents of a paragraph", async () => {
  const indentOpen = ref(false);
  const apply = vi.fn(async () => true);
  const t = show(WordParagraphDialog, { fmt: { indentOpen, format: ref({ indentLeft: 36, indentRight: 0, indentFirst: 0 }), apply } }, "vi");
  indentOpen.value = true;
  await flushPromises();
  expect(t.text("word-para-left")).toBe("1,27");
  await t.type("word-para-left", "-0,75");
  expect(t.marked("word-para-left")).toBe(false);
  expect(await t.apply("word-para-apply")).toBe(true);
  expect(apply).toHaveBeenCalledWith({ leftIndent: cmToTwips(-0.75) }, false);
});

it.each<[OfficeLocale | undefined, string]>([
  ["vi", "10,5"],
  [ENGLISH_WITH_COMMA, "10,5"],
  ["en", "10.5"],
  [undefined, "10.5"],
])("the font size in the bar: %j", (locale, size) => {
  let shown = "";
  mount(
    defineComponent({
      setup() {
        const port = { file: { key: () => "" }, host: () => null, ...(locale === undefined ? {} : { locale: () => locale }) };
        const fmt = useWordFormat({ port, editor: {}, layout: ref(null), range: () => null, caretPosition: () => null, placeKey: () => 0, t: (k: string) => k } as unknown as WordFormatOptions);
        fmt.format.value = { size: 10.5 } as DocxRunFormat;
        const box = fmt.controls.value.find((c) => c.id === "size");
        if (box?.kind === "select") shown = box.value;
        return () => null;
      },
    }),
  );
  expect(shown).toBe(size);
  expect(wordAction("size", shown, null)).toEqual({ size: 10.5 });
});
