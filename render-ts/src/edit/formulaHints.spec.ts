// Formula hints: the function being typed and the argument the caret is in.
import { describe, expect, it } from "vitest";
import { applyCompletion, argContext, completionAt, currentArg, matchFunctions, signatureParts } from "./formulaHints.js";
import { FUNCTION_CATALOG, findFunction } from "./functionCatalog.js";

const at = (draft: string) => completionAt(draft, draft.length);
const arg = (draft: string) => argContext(draft, draft.length);

describe("completionAt", () => {
  it("offers the common functions first behind a `;` and a decimal comma too", () => {
    for (const draft of ["=IF(A1>1,5;su", "=IF(A1>1.5,su", "=A1*1,5+su"]) {
      const c = at(draft)!;
      expect(c.prefix, draft).toBe("su");
      expect(matchFunctions(c.prefix, FUNCTION_CATALOG).slice(0, 2).map((f) => f.name), draft).toEqual(["SUBTOTAL", "SUM"]);
    }
  });

  it("finds a name typed after =, an operator, ( or a comma", () => {
    expect(at("=SU")).toEqual({ prefix: "SU", start: 1, end: 3 });
    expect(at("=1+su")).toMatchObject({ prefix: "su", start: 3 });
    expect(at("=SUM(A1,ro")).toMatchObject({ prefix: "ro", start: 8 });
    expect(at("=IF(A1>0, ve")).toMatchObject({ prefix: "ve", start: 10 });
    expect(at("=SUM(A1,")).toBeNull();
  });

  it("is quiet outside a formula, inside strings, after a sheet name or on a cell reference", () => {
    expect(at("SU")).toBeNull();
    expect(at('="SU')).toBeNull();
    expect(at("=Sheet1!A")).toBeNull();
    expect(at("='My SU")).toBeNull();
    expect(at("=$A")).toBeNull();
    expect(at("=")).toBeNull();
    expect(at("=1")).toBeNull();
  });

  it("covers the rest of the word after the caret and keeps an existing (", () => {
    const c = completionAt("=SUxyz(A1)", 3)!;
    expect(c).toMatchObject({ prefix: "SU", start: 1, end: 6 });
    expect(applyCompletion("=SUM(A1)", { prefix: "SU", start: 1, end: 4 }, "SUM")).toEqual({ draft: "=SUM(A1)", caret: 5 });
    expect(applyCompletion("=SU", { prefix: "SU", start: 1, end: 3 }, "SUM")).toEqual({ draft: "=SUM(", caret: 5 });
  });
});

describe("matchFunctions", () => {
  it("puts common functions first, and those of the same rank in the alphabet's order", () => {
    const first = (p: string, n: number) => matchFunctions(p, FUNCTION_CATALOG, n).map((f) => f.name);
    expect(first("SUB", 2)).toEqual(["SUBTOTAL", "SUBSTITUTE"]);
    expect(first("I", 4)).toEqual(["IF", "IFERROR", "INDEX", "IFNA"]);
    expect(first("ROUND", 3)).toEqual(["ROUND", "ROUNDDOWN", "ROUNDUP"]);
    const entry = (name: string, rank?: number) => ({ name, rank, args: [], en: "", vi: "" });
    const own = [entry("XA"), entry("XB", 2), entry("XC"), entry("XD", 1)];
    expect(matchFunctions("X", own).map((f) => f.name)).toEqual(["XD", "XB", "XA", "XC"]);
  });
  it("lists prefix matches first, then names that contain the text", () => {
    const names = matchFunctions("SU", FUNCTION_CATALOG).map((f) => f.name);
    expect(names.slice(0, 5)).toEqual(["SUBTOTAL", "SUM", "SUMIF", "SUMIFS", "SUMPRODUCT"]);
    expect(matchFunctions("LOOKUP", FUNCTION_CATALOG).map((f) => f.name)).toEqual(["LOOKUP", "VLOOKUP", "XLOOKUP", "HLOOKUP"]);
    expect(matchFunctions("XLO", FUNCTION_CATALOG)[0].name).toBe("XLOOKUP");
    expect(matchFunctions("", FUNCTION_CATALOG)).toEqual([]);
    expect(matchFunctions("ZZZ", FUNCTION_CATALOG)).toEqual([]);
    expect(matchFunctions("a", FUNCTION_CATALOG, 3)).toHaveLength(3);
  });
});

describe("argContext", () => {
  it("tracks the argument by commas", () => {
    expect(arg("=SUM(")).toEqual({ name: "SUM", index: 0 });
    expect(arg("=SUM(A1,")).toEqual({ name: "SUM", index: 1 });
    expect(arg("=sum(A1,B1,")).toEqual({ name: "SUM", index: 2 });
    expect(arg("=SUM(A1)")).toBeNull();
    expect(arg("=A1+2")).toBeNull();
  });

  it("counts commas at the right depth", () => {
    expect(arg("=IF(SUM(A1,B1),")).toEqual({ name: "IF", index: 1 });
    expect(arg("=IF(SUM(A1,B1")).toEqual({ name: "SUM", index: 1 });
    expect(arg("=ROUND((A1+B1)*2,")).toEqual({ name: "ROUND", index: 1 });
    expect(arg("=SUM(A1,{1,2,3},")).toEqual({ name: "SUM", index: 2 });
  });

  it("ignores commas and parentheses inside strings and quoted sheet names", () => {
    expect(arg('=IF(A1="a,b(",')).toEqual({ name: "IF", index: 1 });
    expect(arg('=IF(A1="say ""hi, there""",')).toEqual({ name: "IF", index: 1 });
    expect(arg("=SUM('Sổ, cái'!A1,")).toEqual({ name: "SUM", index: 1 });
    expect(arg('=TEXT(A1,"0,00')).toEqual({ name: "TEXT", index: 1 });
  });

  it("uses the caret, not the end of the draft", () => {
    expect(argContext("=SUM(A1,B1,C1)", 8)).toEqual({ name: "SUM", index: 1 });
    expect(argContext("=SUM(A1,B1,C1)", 14)).toBeNull();
  });
});

describe("signatureParts", () => {
  const bold = (name: string, i: number) =>
    signatureParts(findFunction(name)!, i).filter((p) => p.current).map((p) => p.text);

  it("marks the current argument", () => {
    expect(bold("SUM", 0)).toEqual(["number1"]);
    expect(bold("SUM", 1)).toEqual(["number2, …"]);
    expect(signatureParts(findFunction("LEFT")!, 1).map((p) => p.text).join("")).toBe("LEFT(text, [num_chars])");
  });

  it("keeps the last repeating argument current past the end, and cycles pairs", () => {
    expect(bold("SUM", 7)).toEqual(["number2, …"]);
    const f = findFunction("SUMIFS")!;
    expect(currentArg(f, 3)).toBe(3);
    expect(currentArg(f, 4)).toBe(4);
    expect(currentArg(f, 5)).toBe(3);
    expect(currentArg(f, 6)).toBe(4);
    expect(currentArg(findFunction("IF")!, 5)).toBe(-1);
    expect(bold("IF", 5)).toEqual([]);
  });
});
