// Every tool for drawings, charts, links, notes and pivot tables over a slow save: an undo pressed
// while its write saves takes that write's own step, never the one before. A file of this folder
// that records a step itself and is not in the table fails.
import { readdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { flushPromises } from "@vue/test-utils";
import { CHART, objectTools, PICTURE, SHAPE, type ObjectTools } from "./sheetObjects.testkit";

afterEach(() => void (document.body.innerHTML = ""));

const CALLS = ["deleteDrawing", "moveDrawing", "setDrawingLink", "editChart", "editNote", "clearContents", "refreshPivot", "createPivot", "editPivot", "calculate"];
const choice = { rows: ["Name"], group: "" as const, cols: [], value: ["Qty"], agg: "sum" as const, filters: [], at: null };
const COMMANDS: Record<string, (t: ObjectTools) => unknown> = {
  "a deleted picture": (t) => (t.pick(PICTURE), t.drawings.remove()),
  "a dragged picture": (t) => {
    const p = t.at(PICTURE);
    t.drawings.press(p.x, p.y);
    t.drawings.onMove(new MouseEvent("pointermove") as PointerEvent, { x: p.x, y: p.y + 40 });
    return t.drawings.onUp();
  },
  "a chart's title": (t) => {
    t.answers.push("New");
    return t.drawings.objectMenu(t.at(CHART))!.flatMap((i) => [i, ...(i.children ?? [])]).find((i) => i.id === "chart-title-edit")!.run();
  },
  "a drawing's link": (t) => t.drawings.link.remove(SHAPE),
  "a calculation": (t) => t.calculation.calculate(),
  "a comment": (t) => (t.cells.openComment(), t.cells.saveComment("New")),
  "cleared cells": (t) => t.cells.clearContents(),
  "a refreshed pivot": (t) => t.pivot.refresh("PT"),
  "a new pivot": async (t) => (await t.create.open(), t.create.confirm(choice)),
  "pivot fields": async (t) => {
    await t.fields.open("Data", "PT");
    t.fields.change((s) => ({ ...s, totals: false }));
  },
};
/** The files that record a step themselves: how many calls each has. */
const RECORDS = { useSheetCalculate: 1, useSheetDrawingLinkEdit: 1, useSheetPdfExport: 1, useSheetTabs: 1 };

describe("an undo pressed while a write saves", () => {
  it.each(Object.entries(COMMANDS))("takes the step of %s, not the one before", async (_name, run) => {
    const undone: string[] = [];
    let land: (() => void) | null = null;
    const slow = () => new Promise((done) => (land = () => done({ fileVersion: "v1", revisionId: "own", sheet: "Pivot1", name: "PT2", recalculated: 0 })));
    const t = await objectTools({
      ...Object.fromEntries(CALLS.map((c) => [c, slow])),
      revertOwnerEdit: async (id: string) => (undone.push(id), { fileVersion: "v2", revisionId: "u" }),
    });
    t.editor.record({ sheet: "Data", cells: [], replay: async () => (undone.push("before"), true) });
    void run(t);
    for (let i = 0; i < 50 && !land; i++) await new Promise((r) => setTimeout(r, 2));
    const pressed = t.editor.undo();
    await flushPromises();
    expect(undone).toEqual([]);
    land!();
    await pressed;
    expect(undone).toEqual(["own"]);
    expect(t.editor.undoStack.value).toHaveLength(1);
  });

  it.each<[string, (t: ObjectTools) => unknown]>([
    ["the arrow keys moved a drawing", (t) => (t.pick(PICTURE), t.drawings.handleKey(new KeyboardEvent("keydown", { key: "ArrowDown" })))],
    ["a pivot's fields changed", async (t) => (await t.fields.open("Data", "PT"), t.fields.change((s) => ({ ...s, totals: false })))],
  ])("pressed in the pause after %s, it takes that step", async (_name, run) => {
    const undone: string[] = [];
    const t = await objectTools({ revertOwnerEdit: async (id: string) => (undone.push(id), { fileVersion: "u1", revisionId: "u" }) });
    t.editor.record({ sheet: "Data", cells: [], replay: async () => (undone.push("before"), true) });
    await run(t);
    await t.editor.undo();
    expect(t.sent).toHaveLength(1);
    expect(undone).toEqual(["r1"]);
    expect(t.editor.undoStack.value).toHaveLength(1);
  });

  it("every file that records a step itself is in the table", () => {
    const dir = resolve(__dirname);
    const found: Record<string, number> = {};
    for (const f of readdirSync(dir)) {
      if (!f.endsWith(".ts") || f.endsWith(".spec.ts") || f.endsWith(".testkit.ts")) continue;
      const n = readFileSync(resolve(dir, f), "utf8").match(/\.record\(/g)?.length;
      if (n) found[f.slice(0, -3)] = n;
    }
    expect(found).toEqual(RECORDS);
  });
});
