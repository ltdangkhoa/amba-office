import { describe, expect, it, vi } from "vitest";
import { createApp } from "vue";
import { defaultMessages, provideOfficeI18n, type OfficeMessageKey } from "amba-office-vue";
import { sheetMessages, type SheetTextKey } from "amba-office-vue/sheet";
import { slideMessages, type SlideTextKey } from "amba-office-vue/slides";
import { wordMessages, type WordTextKey } from "amba-office-vue/word";
import { catalogues, chooseLanguage, errorText, language, languageOf, officeTexts, sheetT, sheetTexts, slideT, slideTexts, startLanguage, t, wordT, wordTexts } from ".";

/** Node's own `localStorage` is not usable in tests. */
const storage = new Map<string, string>();
vi.stubGlobal("localStorage", {
  getItem: (key: string) => storage.get(key) ?? null,
  setItem: (key: string, value: string) => void storage.set(key, value),
});

const placeholders = (text: string) => [...text.matchAll(/\{\w+\}/g)].map((m) => m[0]).sort();

describe("the studio's texts", () => {
  const same = (texts: Record<string, string | undefined>, english: Record<string, string | undefined>) => {
    expect(Object.keys(texts).sort()).toEqual(Object.keys(english).sort());
    for (const [key, text] of Object.entries(texts)) {
      expect(text?.trim(), key).toBeTruthy();
      expect(text, key).not.toMatch(/amba/i);
      // A key is named once, as on a Mac: the packages show it as this system has it.
      expect(text, key).not.toMatch(/⌘[^.。]* \/ Ctrl/);
      expect(placeholders(text!), key).toEqual(placeholders(english[key]!));
    }
  };
  for (const [code, texts] of Object.entries(catalogues)) {
    it(`${code} has every key with the same placeholders`, () => same(texts, catalogues.en));
  }
  for (const [code, texts] of Object.entries(sheetTexts)) {
    it(`${code} has every text of the sheet editor`, () => same(texts, sheetMessages));
  }
  for (const code of ["vi", "ja", "ko"] as const) {
    it(`${code} has every text of the Word editor`, () => same(wordTexts[code], wordMessages));
    it(`${code} has every text of the slide editor`, () => same(slideTexts[code]!, slideMessages));
  }
  for (const code of ["ja", "ko"]) {
    it(`${code} has every text of the package's other parts`, () => same(officeTexts[code], defaultMessages.en));
  }

  it("takes the sheet editor's English from the package", () => {
    chooseLanguage("en");
    expect(sheetT("canvas_copied", { count: 2 })).toBe("Copied 2 cells");
    chooseLanguage("vi");
    expect(sheetT("canvas_copied", { count: 2 })).toBe("Đã chép 2 ô");
  });

  it("takes the Word editor's English from the package, but for pictures", () => {
    chooseLanguage("en");
    expect(wordT("word_pages_page_of", { page: 1, total: 2 })).toBe("Page 1/2");
    expect(wordT("wimg_tip")).not.toContain("project");
    chooseLanguage("ko");
    expect(wordT("btn_cancel")).toBe(wordTexts.ko.btn_cancel);
  });

  it.each(["vi", "ja", "ko"] as const)("%s shows ⌘ on a Mac only", (code) => {
    chooseLanguage(code);
    const { t: officeT } = provideOfficeI18n(code, officeTexts, createApp({}));
    const shown = (): [string, string][] => [
      ...Object.keys(sheetMessages).map((k): [string, string] => [k, sheetT(k as SheetTextKey)]),
      ...Object.keys(wordMessages).map((k): [string, string] => [k, wordT(k as WordTextKey)]),
      ...Object.keys(slideMessages).map((k): [string, string] => [k, slideT(k as SlideTextKey)]),
      ...Object.keys(defaultMessages.en).map((k): [string, string] => [k, officeT(k as OfficeMessageKey)]),
    ];
    const platform = vi.spyOn(navigator, "platform", "get").mockReturnValue("MacIntel");
    expect(shown().filter(([, text]) => text.includes("⌘")).length).toBeGreaterThan(30);
    platform.mockReturnValue("Win32");
    expect(shown().filter(([, text]) => /[⌘⌥⇧]/.test(text))).toEqual([]);
    platform.mockRestore();
  });

  it("follows the system at first and keeps a choice", () => {
    storage.clear();
    startLanguage("ko_KR");
    expect(language.value).toBe("ko");
    startLanguage("fr-FR");
    expect(language.value).toBe("en");
    chooseLanguage("ja");
    startLanguage("vi-VN");
    expect(language.value).toBe("ja");
    expect(languageOf(null)).toBeNull();
  });

  it("words an error by its code, and shows no reason it has no words for", () => {
    chooseLanguage("en");
    const log = vi.spyOn(console, "error").mockImplementation(() => {});
    const error = (code: string, kind = "invalid") => ({ kind, code, message: "as sent", currentVersion: null });
    expect(errorText(error("exists"))).toContain("Nothing was overwritten");
    expect(errorText(error("xls_drawing_unsupported"))).toBe(t("binary_refused"));
    expect(errorText(error("xlsb_not_xlsb", "failed"))).toBe(t("error_unreadable"));
    expect(errorText(error("xls_something"))).toBe(t("error_invalid"));
    expect(errorText(error("internal", "failed"))).toBe(t("error_failed"));
    expect(errorText(new Error("plain"))).toBe(t("error_failed"));
    expect(log).toHaveBeenCalledTimes(3);
    log.mockRestore();
    expect(t("close_file", { name: "$&.xlsx" })).toBe("Close $&.xlsx");
  });
});
