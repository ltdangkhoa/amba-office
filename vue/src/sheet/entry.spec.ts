// The grid controller has its own entry (`amba-office-vue/sheet`): a host of the main entry only
// must not load it, nor amba-office-render through it.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { describe, expect, it } from "vitest";
import * as main from "../index";
import * as sheet from "./index";

const SRC = resolve(import.meta.dirname, "..");
/** The lookups on laid-out lines read the renderer's page format; no entry loads them yet. */
const LINES = ["text/find.ts", "text/follow.ts", "text/lines.testkit.ts", "text/lines.ts", "text/links.ts", "text/typed.ts"];

describe("package entries", () => {
  it("the main entry exports nothing from sheet/", () => {
    expect(Object.keys(sheet)).toContain("useSheetGrid");
    expect(Object.keys(main).filter((name) => name in sheet)).toEqual([]);
  });

  it("no file outside sheet/ imports it, nor amba-office-render but for the page and slide editors and the Tauri entry", () => {
    const files = (readdirSync(SRC, { recursive: true }) as string[]).filter((f) => /\.(ts|vue)$/.test(f) && !/\.spec\.ts$/.test(f) && !f.startsWith("sheet/") && !LINES.includes(f));
    expect(files.length).toBeGreaterThan(10);
    const hits = files.filter((f) => /(from|import)\s*\(?\s*["'](\.{1,2}\/sheet(\/[^"']*)?|amba-office-render[^"']*)["']/.test(readFileSync(join(SRC, f), "utf8")) && !/^(word|slides|tauri)\//.test(f));
    expect(hits).toEqual([]);
  });

  it("the main entry does not reach the lookups on laid-out lines", () => {
    const reached = new Set<string>();
    const visit = (file: string) => {
      const name = relative(SRC, file);
      if (reached.has(name)) return;
      reached.add(name);
      for (const [, from] of readFileSync(file, "utf8").matchAll(/(?:from|import)\s*\(?\s*["'](\.{1,2}\/[^"']*)["']/g)) {
        const path = resolve(dirname(file), from);
        const found = [path, `${path}.ts`, join(path, "index.ts")].find((f) => /\.(ts|vue)$/.test(f) && existsSync(f));
        if (found) visit(found);
      }
    };
    visit(join(SRC, "index.ts"));
    expect(reached).toContain("text/quote.ts");
    expect(LINES.filter((f) => reached.has(f))).toEqual([]);
  });
});
