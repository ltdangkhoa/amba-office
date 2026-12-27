// A text that names a key says it for every system: "⌘Z / Ctrl+Z", not "⌘Z" alone. And no source file
// writes ⌘ into a shortcut by hand: `modKey` knows the system.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { defaultMessages } from ".";
import { sheetMessages } from "../sheet";
import { slideMessages } from "../slides";
import { wordMessages } from "../word";

const count = (text: string, what: RegExp) => text.match(what)?.length ?? 0;

describe("the keys in the texts", () => {
  it.each(Object.entries({ ...defaultMessages, sheet: sheetMessages, slides: slideMessages, word: wordMessages }))("%s: each ⌘ has its Ctrl, each ⌥ its Alt or Ctrl", (_, texts) => {
    for (const [key, text] of Object.entries(texts as Record<string, string>)) {
      expect(count(text, /Ctrl/g), key).toBeGreaterThanOrEqual(count(text, /⌘/g));
      if (/⌥/.test(text)) expect(text, key).toMatch(/Alt|Ctrl/);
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
