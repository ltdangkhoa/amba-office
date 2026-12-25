/**
 * Part of amba-office-render (the source of this module).
 *
 * A formula as a person types it, in the form a file has it in: `,` between arguments and `.` for the
 * decimals, whatever the signs of the person. The engine does the same (`numfmt::stored_formula`), and
 * both read the cases of `tests/fixtures/typed_formulas.json`.
 */
import type { NumberLocale } from "./numberLocale.js";

/** What is stored as it is typed: texts, quoted names, brackets (`'` takes the next sign along) and braces. */
const VERBATIM = /"[^"]*(?:"|$)|'[^']*(?:'|$)|\{(?:[^"}]|"[^"]*(?:"|$))*(?:\}|$)/y;

function afterBrackets(s: string, from: number): number {
  let open = 0;
  for (let i = from; i < s.length; i++) {
    if (s[i] === "'") i++;
    else if (s[i] === "[") open++;
    else if (s[i] === "]" && --open === 0) return i + 1;
  }
  return s.length;
}

/** What a call has before its parenthesis: a name, or the call that gives the function (`LAMBDA(x,x)(1,5)`). */
const CALLED = /[\p{Alphabetic}\p{N}_.)]\p{White_Space}*$/u;

/** The calls of a function around each sign, null for what is stored as it is typed. */
function depthsOf(s: string): Array<number | null> {
  const depths = new Array<number | null>(s.length).fill(null);
  /** For each open parenthesis whether it is a call. */
  const open: boolean[] = [];
  let depth = 0;
  for (let i = 0; i < s.length; ) {
    VERBATIM.lastIndex = i;
    const skip = s[i] === "[" ? afterBrackets(s, i) : VERBATIM.test(s) ? VERBATIM.lastIndex : i;
    if (skip > i) {
      i = skip;
      continue;
    }
    if (s[i] === "(") {
      open.push(CALLED.test(s.slice(0, i)));
      if (open[open.length - 1]) depth++;
    } else if (s[i] === ")" && open.pop()) depth--;
    depths[i++] = depth;
  }
  return depths;
}

/** Digits that can have decimals, at the end of what stands before a comma; or nothing, where a value begins. */
const BEFORE = /(?:^|[^\p{L}\p{N}_.$\\:!'\]#])(\d+|[1-9]\d{0,2}(?:\.\d{3})+)$/u;
const VALUE_BEGINS = /(?:^|[=(;+\-*/^&<>])$/;
/** Decimals behind it, and nothing that makes them a reference or a name. */
const AFTER = /^\d+(?:[eE][+-]?\d|(?![\p{L}\p{N}_.$\\:!]))/u;

/**
 * `formula`, typed with the signs `n`, as it is stored. The stored form has no `;` but in braces, texts and
 * names, so one elsewhere says that the formula is typed in the local form: it stands between arguments, and
 * where the decimal sign is a comma, a comma in a number is that sign (`=IF(A1;1,5;2)` is `=IF(A1,1.5,2)`).
 * Without a `;` a comma in a call of a function stands between arguments (`=ROUND(1,5)`), and one outside every
 * call is a decimal sign (`=A1*1,5`, `=A1*(1+0,5)`). A stored formula, and a text that is no formula, come back as they are.
 *
 * A point is never converted, as a stored formula that is opened again has points for its decimals: `=A1*1.000` is A1
 * times 1, also for a person who groups thousands with a point. Only decimals behind it say that its points group
 * (`=A1*1.234,5` is `=A1*1234.5`).
 */
export function storedFormula(formula: string, n: NumberLocale): string {
  if (!formula.startsWith("=") || !/[;,]/.test(formula)) return formula;
  const depths = depthsOf(formula);
  const local = depths.some((d, i) => d !== null && formula[i] === ";");
  let out = "";
  /** Where the last decimal comma stood: a number has one only. */
  let decimal = -1;
  for (let i = 0; i < formula.length; i++) {
    const c = formula[i];
    const depth = depths[i];
    if (depth !== null && c === ";") out += ",";
    else if (depth !== null && c === "," && n.decimal === "," && (local || depth === 0) && AFTER.test(formula.slice(i + 1))) {
      const before = formula.slice(0, i);
      const int = BEFORE.exec(before)?.[1];
      if (int ? i - int.length - 1 !== decimal || decimal < 0 : VALUE_BEGINS.test(before)) {
        // `1.234,5`: the points stand between thousands.
        if (int) out = out.slice(0, out.length - int.length) + int.replace(/\./g, "");
        out += ".";
        decimal = i;
      } else out += ",";
    } else out += c;
  }
  return out;
}
