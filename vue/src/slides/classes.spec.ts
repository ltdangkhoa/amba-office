// @vitest-environment node
// The slide editor has a stylesheet of its own, dist/slides.css: every `ao:` utility its components name is in it,
// it styles nothing else, and every variable it reads is one the main sheet sets.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

const here = import.meta.dirname;
const css = readFileSync(join(here, "../../dist/slides.css"), "utf8");
const main = readFileSync(join(here, "../../dist/amba-office-vue.css"), "utf8");
const escape = (cls: string) => "." + cls.replace(/[^A-Za-z0-9_-]/g, (c) => `\\${c}`);

describe("dist/slides.css", () => {
  it("has every utility the components name", () => {
    const used = new Set<string>();
    for (const f of readdirSync(here).filter((n) => n.endsWith(".vue"))) for (const m of readFileSync(join(here, f), "utf8").matchAll(/\bao:[^\s"'`)]*(?:\([^\s"'`]*\)\]!?)?/g)) used.add(m[0]);
    expect(used.size).toBeGreaterThan(20);
    expect([...used].filter((c) => !css.includes(escape(c)))).toEqual([]);
  });

  it("styles only elements with a utility, and sets no theme", () => {
    const rules = css.replace(/\/\*[\s\S]*?\*\//g, "").replace(/@keyframes[^{]*\{(?:[^{}]*\{[^{}]*\})*[^{}]*\}/g, "");
    const selectors = [...rules.matchAll(/([^{};]+)\{/g)].map((m) => m[1].trim()).filter((s) => s && !s.startsWith("@"));
    expect(selectors.length).toBeGreaterThan(20);
    expect(selectors.filter((s) => !/\.ao\\:|\[class\*="ao:"\]/.test(s))).toEqual([]);
  });

  it("reads only variables the main sheet has", () => {
    const read = new Set([...css.matchAll(/var\((--ao-[\w-]+)(,?)/g)].filter((m) => !m[2]).map((m) => m[1]));
    expect([...read].filter((v) => !main.includes(`${v}:`) && !css.includes(`${v}:`))).toEqual([]);
  });
});
