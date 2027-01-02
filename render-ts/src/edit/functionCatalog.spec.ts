// The catalogue lists every function the evaluator computes. The names are read
// from the evaluator's own match arms, so adding a function there without an entry fails here.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { FUNCTION_CATALOG, parseArg } from "./functionCatalog.js";

// The crate's Rust sources: `<crate>/render-ts/src/edit` → `<crate>/src`, the same in the public
// repository, where render-ts sits next to `src`.
const DIR = resolve(import.meta.dirname, "../../../src");
const FILES = ["evaluator_functions.rs", "evaluator_text_fns.rs", "evaluator_math_fns.rs", "evaluator_stats.rs", "evaluator_finance.rs", "evaluator_times.rs", "evaluator_numbers.rs", "evaluator_assets.rs", "evaluator_parts.rs", "evaluator_criteria.rs", "evaluator_dates.rs", "evaluator_lookup.rs", "evaluator_xlookup.rs", "evaluator_spill.rs", "evaluator_spill_fns.rs", "evaluator_spill_shape.rs", "evaluator.rs"];
const WITHOUT_ARGS = new Set(["NA", "NOW", "PI", "TODAY"]);
/** Arms that are not functions: DATEDIF units and the text of TRUE/FALSE. */
const NOT_FUNCTIONS = new Set(["D", "M", "Y", "YM", "MD", "YD", "TRUE", "FALSE"]);

function evaluatorFunctions(): Set<string> {
  const names = new Set<string>();
  for (const f of FILES) {
    const src = readFileSync(resolve(DIR, f), "utf8").split("#[cfg(test)]")[0];
    for (const m of src.matchAll(/^\s*(?:\|\s*)?((?:"[A-Z][A-Z0-9.]*"\s*\|?\s*)+)=>/gm)) {
      for (const n of m[1].matchAll(/"([A-Z0-9.]+)"/g)) if (!NOT_FUNCTIONS.has(n[1])) names.add(n[1]);
    }
  }
  // The `IS*` tests are a list (`IS_FNS`) of the lifting table, not match arms.
  const lift = readFileSync(resolve(DIR, "evaluator_spill_lift.rs"), "utf8");
  const list = lift.match(/IS_FNS: &\[&str\] = &\[([^\]]*)\]/);
  for (const n of list?.[1].matchAll(/"([A-Z0-9]+)"/g) ?? []) names.add(n[1]);
  // So are the statistics of `evaluator_series.rs`; the functions beside them stand in a condition.
  const series = readFileSync(resolve(DIR, "evaluator_series.rs"), "utf8").split("#[cfg(test)]")[0];
  for (const l of series.matchAll(/const OF_\w+: &\[&str\] = &\[([^\]]*)\]/g)) {
    for (const n of l[1].matchAll(/"([A-Z0-9.]+)"/g)) names.add(n[1]);
  }
  for (const m of series.matchAll(/^ *"(XNPV|FORECAST|TREND)"[^=]*=>/gm)) for (const n of m[0].matchAll(/"([A-Z.]+)"/g)) names.add(n[1]);
  // `let_vars.rs` writes it out before the evaluator reads it.
  names.add("LET");
  return names;
}

describe("function catalogue", () => {
  it("has an entry for every function the evaluator computes, and no other", () => {
    const wanted = [...evaluatorFunctions()].sort();
    expect(wanted.length).toBeGreaterThan(50);
    expect(FUNCTION_CATALOG.map((f) => f.name).sort()).toEqual(wanted);
  });

  it("is sorted, without duplicates, each entry described in vi and en", () => {
    const names = FUNCTION_CATALOG.map((f) => f.name);
    expect(names).toEqual([...names].sort());
    expect(new Set(names).size).toBe(names.length);
    for (const f of FUNCTION_CATALOG) {
      expect(f.en.length, f.name).toBeGreaterThan(3);
      expect(f.vi.length, f.name).toBeGreaterThan(3);
      expect(f.vi.toLowerCase(), f.name).not.toContain(`t${String.fromCharCode(0x1ec7)}p`); // vi text says "file", not the native word
      expect(f.args.length > 0, f.name).toBe(!WITHOUT_ARGS.has(f.name));
    }
  });

  it("reads optional and repeating arguments", () => {
    expect(parseArg("[num_chars]")).toEqual({ name: "num_chars", optional: true, repeat: false });
    expect(parseArg("number2…")).toEqual({ name: "number2", optional: false, repeat: true });
  });
});
