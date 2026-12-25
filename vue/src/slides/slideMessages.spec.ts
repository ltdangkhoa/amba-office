import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { slideMessages, slideText } from "./index";

describe("the slide editor's English texts", () => {
  it("has a text for every key, free of any host's name, and no key nobody asks for", () => {
    const own = (readdirSync(import.meta.dirname) as string[]).filter((f) => /\.(ts|vue)$/.test(f) && !/\.(spec|testkit)\.ts$|^slideMessages\.ts$/.test(f));
    const code = own.map((f) => readFileSync(join(import.meta.dirname, f), "utf8")).join("\n");
    const made = [...code.matchAll(/`([a-z][a-z0-9_]*_)\$\{/g)].map((m) => m[1]);
    for (const [key, text] of Object.entries(slideMessages)) {
      expect(text.trim(), key).not.toBe("");
      expect(text, key).not.toMatch(/amba|agent|owner/i);
      expect(new RegExp(`["'\`]${key}["'\`]`).test(code) || made.some((m) => key.startsWith(m)), `${key} is asked for`).toBe(true);
    }
  });

  it("fills placeholders, keeps unknown ones, and takes a host's text first", () => {
    expect(slideText("slides_slide_of", { slide: 2, total: 9 })).toContain("2");
    expect(slideText("slides_slide_of")).toContain("{slide}");
    expect(slideText("btn_cancel", {}, { btn_cancel: "Abbrechen" })).toBe("Abbrechen");
  });
});
