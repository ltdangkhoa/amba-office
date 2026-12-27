// @vitest-environment node
// Every `ao:` utility the components name is in the committed stylesheet, so a class that
// Tailwind could not read (a typo, a dynamic name) fails here rather than drawing unstyled.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

const here = new URL(".", import.meta.url).pathname;
const css = readFileSync(join(here, "../dist/amba-office-vue.css"), "utf8");
const escape = (cls: string) => "." + cls.replace(/[^A-Za-z0-9_-]/g, (c) => `\\${c}`);

function used(dir: string): Set<string> {
  const out = new Set<string>();
  for (const f of readdirSync(join(here, dir)).filter((n) => n.endsWith(".vue"))) {
    for (const m of readFileSync(join(here, dir, f), "utf8").matchAll(/\bao:[^\s"'`)]+/g)) out.add(m[0]);
  }
  return out;
}

/** Text of every source of the package. */
const sources = () => readdirSync(here, { recursive: true, encoding: "utf8" }).filter((n) => /\.(vue|ts)$/.test(n) && !/\.(spec|testkit)\.ts$/.test(n)).map((n) => [n, readFileSync(join(here, n), "utf8")] as const);

describe("component classes", () => {
  // Without a host's reset the sides that have no width of their own are 3 px wide then.
  it("border-solid is only on a box with a width for all four sides", () => {
    const loose = sources().flatMap(([file, text]) => [...text.matchAll(/["'`][^"'`\n]*ao:border-solid[^"'`\n]*["'`]/g)].map((m) => m[0]).filter((c) => !/ao:border(?=\s)|ao:\[border-width:/.test(c)).map((c) => `${file}: ${c}`));
    expect(loose).toEqual([]);
  });

  for (const [dir, min] of [["format-bar", 50], ["tool-tabs", 15], ["sheet-tabs", 60], ["find", 40], ["sort-filter", 60], ["formula-bar", 40], ["grid-controls", 60], ["pivot", 60], ["notes", 50], ["history", 40], ["context-menu", 30], ["sheet", 25]] as const) {
    it(`${dir}: all compiled into dist/amba-office-vue.css`, () => {
      const classes = used(dir);
      expect(classes.size).toBeGreaterThan(min);
      expect([...classes].filter((c) => !css.includes(escape(c)))).toEqual([]);
    });
  }
});
