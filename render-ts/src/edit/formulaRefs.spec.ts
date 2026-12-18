// References in a formula being edited — found with their spans and colours, where
// one may be inserted, the text of an inserted reference, and F4's $ cycle.
import { describe, expect, it } from "vitest";
import { canInsertRef, closeFormula, colorRuns, cycleAbsolute, findRefs, refText, REF_COLORS, rectOf, sheetPrefix } from "./formulaRefs.js";

describe("formula references", () => {
  it("finds cells, ranges, whole columns and rows, with sheets, skipping strings and function names", () => {
    const refs = findRefs(`=SUM(A1:B3)+$C$2*'Sổ cái'!D4+Data!E5+LOG10(F6)+"G7"+H:H+2:3`);
    expect(refs.map((r) => r.text)).toEqual(["A1:B3", "$C$2", "'Sổ cái'!D4", "Data!E5", "F6", "H:H", "2:3"]);
    expect(refs.map((r) => r.sheet)).toEqual([null, null, "Sổ cái", "Data", null, null, null]);
    expect(refs[0].rect).toEqual({ firstRow: 0, lastRow: 2, firstCol: 0, lastCol: 1 });
    expect(refs[5].rect).toMatchObject({ firstCol: 7, lastCol: 7, firstRow: 0 });
    expect(refs[6].rect).toMatchObject({ firstRow: 1, lastRow: 2, firstCol: 0 });
    expect(findRefs("A1+B2")).toEqual([]); // not a formula
    expect(findRefs("=SUM(1,2)")).toEqual([]);
    expect(rectOf("XFE1")).toBeNull();
  });

  it("colours references in order of appearance; equal references share a colour", () => {
    const refs = findRefs("=A1+B2+a1+$B$2+C3");
    expect(refs.map((r) => r.color)).toEqual([0, 1, 0, 1, 2]);
    const many = findRefs("=" + Array.from({ length: 9 }, (_, i) => `A${i + 1}`).join("+"));
    expect(many[7].color).toBe(0); // the palette cycles
    expect(colorRuns("=A1+2")).toEqual([
      { text: "=", color: null },
      { text: "A1", color: REF_COLORS[0] },
      { text: "+2", color: null },
    ]);
  });

  it("allows a reference after =, (, separators and operators, not inside a string", () => {
    expect(canInsertRef("=", 1)).toBe(true);
    expect(canInsertRef("=SUM(", 5)).toBe(true);
    expect(canInsertRef("=SUM(A1, ", 9)).toBe(true);
    expect(canInsertRef("=A1+", 4)).toBe(true);
    expect(canInsertRef("=A1", 3)).toBe(false);
    expect(canInsertRef('="a+', 4)).toBe(false);
    expect(canInsertRef("abc+", 4)).toBe(false);
    expect(canInsertRef("=5%", 3)).toBe(false);
  });

  it("writes inserted references, quoting sheet names when needed", () => {
    expect(refText({ firstRow: 1, lastRow: 1, firstCol: 1, lastCol: 1 })).toBe("B2");
    expect(refText({ firstRow: 0, lastRow: 2, firstCol: 0, lastCol: 2 })).toBe("A1:C3");
    expect(refText({ firstRow: 0, lastRow: 0, firstCol: 0, lastCol: 0 }, "Sổ cái")).toBe("'Sổ cái'!A1");
    expect(sheetPrefix("Data")).toBe("Data!");
    expect(sheetPrefix("KQ 2025")).toBe("'KQ 2025'!");
    expect(sheetPrefix("A1")).toBe("'A1'!");
    expect(sheetPrefix("Bob's")).toBe("'Bob''s'!");
  });

  it("F4 cycles $ on the reference at the caret, both corners of a range together", () => {
    const steps: string[] = [];
    let d = "=B2+1";
    for (let i = 0; i < 4; i++) {
      const out = cycleAbsolute(d, 3)!;
      d = out.draft;
      steps.push(d);
    }
    expect(steps).toEqual(["=$B$2+1", "=B$2+1", "=$B2+1", "=B2+1"]);
    expect(cycleAbsolute("=SUM(A1:B3)", 7)).toEqual({ draft: "=SUM($A$1:$B$3)", start: 5, end: 14 });
    expect(cycleAbsolute("=Data!C3", 8)?.draft).toBe("=Data!$C$3");
    expect(cycleAbsolute("=1+2", 2)).toBeNull();
  });
});

// Same cases as the host's editor spec, which also checks that the editor commits the result.
describe("closeFormula", () => {
  it("closes what is open, ignoring strings and quoted sheet names", () => {
    expect(closeFormula("=SUM(A1,'Sổ cái'!B4")).toBe("=SUM(A1,'Sổ cái'!B4)");
    expect(closeFormula("=ROUND(SUM(A1:A3")).toBe("=ROUND(SUM(A1:A3))");
    expect(closeFormula(`=IF(A1=")",1`)).toBe(`=IF(A1=")",1)`);
    expect(closeFormula("=SUM('Q(1)'!A1")).toBe("=SUM('Q(1)'!A1)");
    expect(closeFormula("=SUM('It''s'!A1")).toBe("=SUM('It''s'!A1)");
    expect(closeFormula("=SUM(A1 ")).toBe("=SUM(A1)");
    // Unchanged: balanced, not a formula, too many closes, an open string.
    expect(closeFormula("=SUM(A1)")).toBe("=SUM(A1)");
    expect(closeFormula("(chưa xong")).toBe("(chưa xong");
    expect(closeFormula("=A1)+(B2")).toBe("=A1)+(B2");
    expect(closeFormula(`=CONCAT("(abc`)).toBe(`=CONCAT("(abc`);
  });
});
