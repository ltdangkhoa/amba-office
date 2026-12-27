import { describe, expect, it, vi } from "vitest";
import { catalogues, chooseLanguage, language, languageOf, startLanguage, t } from ".";

/** Node's own `localStorage` is not usable in tests. */
const storage = new Map<string, string>();
vi.stubGlobal("localStorage", {
  getItem: (key: string) => storage.get(key) ?? null,
  setItem: (key: string, value: string) => void storage.set(key, value),
});

const placeholders = (text: string) => [...text.matchAll(/\{\w+\}/g)].map((m) => m[0]).sort();

describe("the texts of the window", () => {
  for (const [code, texts] of Object.entries(catalogues)) {
    it(`${code} has every key with the same placeholders`, () => {
      expect(Object.keys(texts).sort()).toEqual(Object.keys(catalogues.en).sort());
      for (const [key, text] of Object.entries(texts)) {
        expect(text.trim(), key).toBeTruthy();
        expect(text, key).not.toMatch(/amba/i);
        expect(placeholders(text), key).toEqual(placeholders(catalogues.en[key as keyof typeof texts]));
      }
    });
  }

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

  it("puts a name into its place as it is", () => {
    chooseLanguage("en");
    expect(t("close_file", { name: "$&.xlsx" })).toBe("Close $&.xlsx");
  });
});
