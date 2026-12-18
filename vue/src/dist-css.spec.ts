// @vitest-environment node
// The committed sheet styles only what the package renders: no reset, no element rules. A host
// keeps its own preflight; the package must not add a second one.
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const css = readFileSync(new URL("../dist/amba-office-vue.css", import.meta.url), "utf8");

/** The @keyframes blocks: their `from` / `to` steps are not selectors. */
const KEYFRAMES = /@keyframes\s+([\w-]+)\s*\{(?:[^{}]*\{[^{}]*\})*[^{}]*\}/g;

/** Selector lists of every style rule (at-rule preludes such as @property are skipped). */
function selectorLists(sheet: string): string[] {
  const out: string[] = [];
  const text = sheet.replace(/\/\*[\s\S]*?\*\//g, "").replace(KEYFRAMES, "");
  const re = /([^{};]+)\{/g;
  for (let m = re.exec(text); m; m = re.exec(text)) {
    const prelude = m[1].trim();
    if (!prelude || prelude.startsWith("@")) continue;
    out.push(prelude);
  }
  return out;
}

/** Splits a selector into compound selectors and reports those with a type or universal part. */
function elementCompounds(selector: string): string[] {
  const flat = selector
    .replace(/\\./g, "_") // escaped characters in class names
    .replace(/\[[^\]]*\]/g, "[]") // attribute values
    .replace(/\((?:[^()]|\([^()]*\))*\)/g, "()"); // :where(...), :not(...), :is(...)
  return flat
    .split(/\s*[>+~]\s*|\s+/)
    .filter((compound) => /^(\*|[a-zA-Z])/.test(compound));
}

const SCOPED = /\.ao\\:|\[class\*="ao:"\]/;
const THEME = /^(:root|:host|\[data-theme="(light|dark)"\]|\.light|\.dark)$/;

describe("dist/amba-office-vue.css", () => {
  const lists = selectorLists(css);

  it("has rules, and the theme variables", () => {
    expect(lists.length).toBeGreaterThan(20);
    expect(css).toContain("--ao-color-primary:");
    expect(css).not.toMatch(/@layer (base|components|utilities|theme)\b/);
  });

  it("has no element or universal selectors outside the package's own scopes", () => {
    const offenders: string[] = [];
    for (const list of lists) {
      // A comma escaped inside a class name (`ao:grid-cols-[repeat(5,24px)]`) separates nothing.
      for (const raw of list.split(/(?<!\\),/)) {
        const selector = raw.trim();
        if (THEME.test(selector)) continue;
        if (!SCOPED.test(selector)) {
          offenders.push(selector);
          continue;
        }
        // Scoped: every compound that names an element must itself carry the scope.
        if (elementCompounds(selector).length && !/^:where\(\[class\*="ao:"\]\)/.test(selector)) offenders.push(selector);
      }
    }
    expect(offenders).toEqual([]);
  });

  it("names its keyframes with the package prefix", () => {
    const names = [...css.matchAll(KEYFRAMES)].map((m) => m[1]);
    expect(names.length).toBeGreaterThan(0);
    expect(names.filter((n) => !n.startsWith("ao-"))).toEqual([]);
  });

  it("the checker catches resets", () => {
    const bad = selectorLists("html, body { margin: 0 } *, ::before { box-sizing: border-box } button { color: red }");
    expect(bad.flatMap((l) => l.split(",")).filter((s) => !SCOPED.test(s) && !THEME.test(s.trim()))).toHaveLength(5);
    expect(elementCompounds("div > .x")).toEqual(["div"]);
  });
});
