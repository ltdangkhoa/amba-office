// The Word page view has its own entry (`amba-office-vue/word`): a host of the main entry only
// must not load it.
import { readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, it } from "vitest";
import * as main from "../index";
import * as word from "./index";

const SRC = resolve(import.meta.dirname, "..");

describe("package entries", () => {
  it("the main entry exports nothing from word/", () => {
    expect(Object.keys(word)).toContain("useWordPort");
    expect(Object.keys(main).filter((name) => name in word)).toEqual([]);
  });

  it("no file outside word/ imports it but the Tauri entry", () => {
    const files = (readdirSync(SRC, { recursive: true }) as string[]).filter((f) => /\.(ts|vue)$/.test(f) && !/\.spec\.ts$/.test(f) && !/^(word|tauri)\//.test(f));
    expect(files.length).toBeGreaterThan(10);
    const hits = files.filter((f) => /(from|import)\s*\(?\s*["'](\.{1,2}\/word(\/[^"']*)?)["']/.test(readFileSync(join(SRC, f), "utf8")));
    expect(hits).toEqual([]);
  });
});
