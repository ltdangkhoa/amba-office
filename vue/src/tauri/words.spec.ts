import { describe, expect, it, vi } from "vitest";
import { computed, effectScope, nextTick, ref } from "vue";
import { defaultMessages } from "../i18n";
import { sheetMessages, sheetText } from "../sheet/sheetMessages";
import { slideMessages } from "../slides/slideMessages";
import { wordMessages, wordText } from "../word/wordMessages";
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
});
