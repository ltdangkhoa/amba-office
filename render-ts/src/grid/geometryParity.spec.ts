// Copy of the AMBA app spec `src/components/spreadsheet/canvas/geometryParity.spec.ts` at commit 71782aa38, adapted to
// the package copies (`.js` imports; no formula view, tile client, charts or AMBA marks).
// TASK-765: the canvas geometry and the crate's `SheetLayout::cell_at` / `SheetGrid::hit` run
// the same case table (`src-tauri/crates/amba-office/tests/fixtures/sheet_hit_cases.json`), so a
// host hit-testing with the crate lands on the cell the canvas grid draws there.
import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import type { SheetLayoutJson } from "./sheetLayout.js";
import { SheetGeometry, type Hit } from "./geometry.js";

interface Case {
  x: number;
  y: number;
  scrollLeft: number;
  scrollTop: number;
  hit: Hit;
}
type LayoutJson = SheetLayoutJson;
const fixture = JSON.parse(
  fs.readFileSync(path.resolve(import.meta.dirname, "../../../tests/fixtures/sheet_hit_cases.json"), "utf8"),
) as { layouts: Array<{ name: string; layout: LayoutJson; cases: Case[] }> };

describe("canvas hit testing matches the crate (shared case table)", () => {
  for (const named of fixture.layouts) {
    it(named.name, () => {
      const geo = SheetGeometry.fromLayout(named.layout);
      for (const c of named.cases) {
        expect(geo.hit(c.x, c.y, { width: 2000, height: 1000, scrollLeft: c.scrollLeft, scrollTop: c.scrollTop }), JSON.stringify(c)).toEqual(c.hit);
      }
    });
  }

  it("covers every hit area", () => {
    const areas = new Set(fixture.layouts.flatMap((l) => l.cases.map((c) => c.hit.area)));
    expect([...areas].sort()).toEqual(["cell", "colHeader", "corner", "rowHeader"]);
  });
});
