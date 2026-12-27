import { describe, expect, it, vi } from "vitest";
import { computed, createApp, effectScope, nextTick, ref } from "vue";
import { defaultMessages, provideOfficeI18n, type OfficeMessageKey } from "../i18n";
import type { SheetTextKey } from "../sheet/sheetEditPorts";
import { sheetMessages, sheetText } from "../sheet/sheetMessages";
import { slideMessages, slideText, type SlideTextKey } from "../slides/slideMessages";
import { wordMessages, wordText, type WordTextKey } from "../word/wordMessages";
import { editorMessages } from "./editorMessages";
import { loadedTexts, loadTexts, officeErrorText, textLanguage, useWords, wordsOf } from "./words";

const placeholders = (text: string) => [...text.matchAll(/\{\w+\}/g)].map((m) => m[0]).sort();
type Catalogue = Record<string, string | undefined>;

describe("the texts of the editors", () => {
  const same = (texts: Catalogue | undefined, english: Catalogue) => {
    expect(Object.keys(texts ?? {}).sort()).toEqual(Object.keys(english).sort());
    for (const [key, text] of Object.entries(texts!)) {
      expect(text?.trim(), key).toBeTruthy();
      expect(text, key).not.toMatch(/amba/i);
      // A key is named once, as on a Mac: the editors show it as this system has it.
      expect(text, key).not.toMatch(/⌘[^.。]* \/ Ctrl/);
      expect(placeholders(text!), key).toEqual(placeholders(english[key]!));
    }
  };

  // First: later tests load them.
  it("a language is loaded when it is asked for, and no other", async () => {
    expect([loadedTexts("ja"), loadedTexts("ko")]).toEqual([{}, {}]);
    await loadTexts("ja-JP");
    expect([!!loadedTexts("ja").sheet, loadedTexts("ko")]).toEqual([true, {}]);
  });

  for (const code of ["vi", "ja", "ko"]) {
    it(`${code} has every text of saving, closing and errors`, async () => same((await loadTexts(code)).editor, editorMessages));
    it(`${code} has every text of the sheet editor`, async () => same((await loadTexts(code)).sheet, sheetMessages));
    it(`${code} has every text of the Word editor`, async () => same((await loadTexts(code)).word, wordMessages));
    it(`${code} has every text of the slide editor`, async () => same((await loadTexts(code)).slides, slideMessages));
    it(`${code} has every text of the parts the editors share`, async () => same((await loadTexts(code)).parts ?? defaultMessages[code], defaultMessages.en));
  }

  it.each(["vi", "ja", "ko"])("%s shows ⌘ on a Mac only", async (code) => {
    const { sheet, word, slides, parts } = await loadTexts(code);
    const { t: partText } = provideOfficeI18n(code, parts ? { [code]: parts } : {}, createApp({}));
    const shown = (): [string, string][] => [
      ...(Object.keys(sheetMessages) as SheetTextKey[]).map((k): [string, string] => [k, sheetText(k, undefined, sheet)]),
      ...(Object.keys(wordMessages) as WordTextKey[]).map((k): [string, string] => [k, wordText(k, undefined, word)]),
      ...(Object.keys(slideMessages) as SlideTextKey[]).map((k): [string, string] => [k, slideText(k, undefined, slides)]),
      ...(Object.keys(defaultMessages.en) as OfficeMessageKey[]).map((k): [string, string] => [k, partText(k)]),
    ];
    const platform = vi.spyOn(navigator, "platform", "get").mockReturnValue("MacIntel");
    expect(shown().filter(([, text]) => text.includes("⌘")).length).toBeGreaterThan(30);
    platform.mockReturnValue("Win32");
    expect(shown().filter(([, text]) => /[⌘⌥⇧]/.test(text))).toEqual([]);
    platform.mockRestore();
  });

  it("takes English from the editors themselves, but for pictures", async () => {
    const { sheet, word } = await loadTexts("en");
    expect(sheetText("canvas_copied", { count: 2 }, sheet)).toBe("Copied 2 cells");
    expect(sheetText("canvas_copied", { count: 2 }, (await loadTexts("vi")).sheet)).toBe("Đã chép 2 ô");
    expect(wordText("word_pages_page_of", { page: 1, total: 2 }, word)).toBe("Page 1/2");
    expect(wordText("wimg_tip", undefined, word)).not.toContain("project");
  });

  it("a language without texts is shown in English", () => {
    expect(["vi-VN", "ko_KR", "fr", "", "constructor"].map(textLanguage)).toEqual(["vi", "ko", "en", "en", "en"]);
  });

  it("follows the language, and keeps the app's words", async () => {
    const language = ref("en");
    const scope = effectScope();
    const words = scope.run(() => useWords(() => language.value, () => ({ editor: { saving: "One moment" } })))!;
    await words.ready;
    expect([words.t("saved"), words.t("saving")]).toEqual(["Saved", "One moment"]);
    await loadTexts("vi");
    language.value = "vi-VN";
    await nextTick();
    expect([words.t("saved"), words.t("saving"), words.language.value]).toEqual([(await loadTexts("vi")).editor!.saved, "One moment", "vi"]);
    scope.stop();
  });

  it("words an error by its code, and shows no reason it has no words for", async () => {
    const log = vi.spyOn(console, "error").mockImplementation(() => {});
    const { t, errorText } = wordsOf(computed(() => ({})));
    const error = (code: string, kind = "invalid") => ({ kind, code, message: "as sent", currentVersion: null });
    expect(errorText(error("exists"))).toContain("Nothing was overwritten");
    expect(errorText(error("xls_drawing_unsupported"))).toBe(t("binary_refused"));
    expect(errorText(error("xlsb_not_xlsb", "failed"))).toBe(t("error_unreadable"));
    expect(errorText(error("xls_something"))).toBe(t("error_invalid"));
    expect(errorText(error("internal", "failed"))).toBe(t("error_failed"));
    expect(errorText(new Error("plain"))).toBe(t("error_failed"));
    expect(log).toHaveBeenCalledTimes(3);
    log.mockRestore();
    expect(await officeErrorText(error("exists"), "vi")).toBe((await loadTexts("vi")).editor!.error_exists);
  });

  it("says the numbers of a file over a limit in every language, bytes in MB", async () => {
    const log = vi.spyOn(console, "error").mockImplementation(() => {});
    const over = (code: string, params?: Record<string, string>) => ({ kind: "invalid", code, message: "as sent", currentVersion: null, params });
    const { t, errorText } = wordsOf(computed(() => ({})));
    expect(errorText(over("too_large", { max: String(100 * 1024 * 1024), found: "110205338" }))).toBe("The file is too large to be shown here: 105.1 MB, and at most 100 MB is shown.");
    // Without its numbers the text is of no use.
    expect(errorText(over("too_large"))).toBe(t("error_invalid"));
    for (const language of ["en", "vi", "ja", "ko"]) {
      const said = (code: string, params?: Record<string, string>) => officeErrorText(over(code, params), language);
      expect(await said("document_too_large", { max: String(16 * 1024 * 1024) })).toMatch(/\b16\s?MB/);
      expect(await said("document_too_long", { max: "2000" })).toContain("2000");
      const deck = await said("deck_too_long", { max: "1000", found: "4000" });
      expect(deck).toContain("1000");
      expect(deck).toContain("4000");
      expect(await said("read_timeout")).not.toBe(await said("something_else"));
    }
    log.mockRestore();
  });
});
