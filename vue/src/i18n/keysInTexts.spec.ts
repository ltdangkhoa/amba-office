// A text names a key once, with the Mac's signs, and no text shows ⌘ to a person without a Mac. And no source
// file writes ⌘ into a shortcut by hand: `modKey` knows the system.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { createApp } from "vue";
import { afterEach, describe, expect, it, vi } from "vitest";
import { defaultMessages, provideOfficeI18n, type OfficeMessageKey } from ".";
import { sheetMessages, sheetText, type SheetTextKey } from "../sheet";
import { slideMessages, slideText, type SlideTextKey } from "../slides";
import { wordMessages, wordText, type WordTextKey } from "../word";

const office = (locale: string) => {
  const { t } = provideOfficeI18n(locale, {}, createApp({}));
  return (key: string) => t(key as OfficeMessageKey);
};
const all: Array<[string, object, (key: string) => string]> = [
  ...Object.entries(defaultMessages).map(([code, texts]): [string, object, (key: string) => string] => [code, texts, office(code)]),
  ["sheet", sheetMessages, (key) => sheetText(key as SheetTextKey)],
  ["slides", slideMessages, (key) => slideText(key as SlideTextKey)],
  ["word", wordMessages, (key) => wordText(key as WordTextKey)],
];

describe("the keys in the texts", () => {
  afterEach(() => void vi.restoreAllMocks());

  it.each(all)("%s: ⌘ on a Mac, Ctrl elsewhere", (_, texts, t) => {
    const platform = vi.spyOn(navigator, "platform", "get");
    const withKeys = Object.entries(texts as Record<string, string>).filter(([, text]) => /[⌘⌥⇧]/.test(text));
    expect(withKeys.length).toBeGreaterThan(3);
    for (const [key, text] of withKeys) {
      expect(text, `${key} names each key once`).not.toMatch(/⌘[^.]* \/ Ctrl/);
      platform.mockReturnValue("MacIntel");
      expect(t(key), key).toMatch(/[⌘⌥⇧]/);
      platform.mockReturnValue("Win32");
      expect(t(key), key).not.toMatch(/[⌘⌥⇧]/);
      expect(t(key), key).toMatch(/Ctrl|Alt|Shift/);
    }
  });

  it("no shortcut or tooltip is written for a Mac alone", () => {
    const src = join(import.meta.dirname, "..");
    const files = (readdirSync(src, { recursive: true }) as string[]).filter((f) => /\.(ts|vue)$/.test(f) && !/\.spec\.ts$/.test(f));
    expect(files.length).toBeGreaterThan(100);
    const fixed = files.filter((f) => /shortcut: "[⌘⇧⌥]|\(⌘\w\)`/.test(readFileSync(join(src, f), "utf8")));
    expect(fixed).toEqual([]);
  });
});
