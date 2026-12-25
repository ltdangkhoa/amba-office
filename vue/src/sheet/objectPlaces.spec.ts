// A drag, a question or a box over the grid belongs to the sheet and the file it was opened on: with
// another sheet shown its write still goes to the first one; after someone else's change, or with
// another file shown, it is refused and says so.
import { afterEach, describe, expect, it } from "vitest";
import { flushPromises } from "@vue/test-utils";
import type { SheetMenuItem } from ".";
import { CHART, objectTools, PICTURE, SHAPE, type ObjectTools } from "./sheetObjects.testkit";

afterEach(() => void (document.body.innerHTML = ""));

const move = (t: ObjectTools) => {
  const p = t.at(PICTURE);
  t.drawings.press(p.x, p.y);
  t.drawings.onMove(new MouseEvent("pointermove") as PointerEvent, { x: p.x, y: p.y + 40 });
};
const child = (items: SheetMenuItem[] | null, id: string) => items!.flatMap((i) => [i, ...(i.children ?? [])]).find((i) => i.id === id)!;
/** Chooses the chart command `id`, whose question waits; the returned function answers it. */
const asks = (id: string, answer: string) => (t: ObjectTools) => {
  let go!: (v: string) => void;
  t.answers.push(new Promise((r) => (go = r)));
  child(t.drawings.objectMenu(t.at(CHART)), id).run();
  return () => go(answer);
};
const choice = { rows: ["Name"], group: "" as const, cols: [], value: ["Qty"], agg: "sum" as const, filters: [], at: null };

/** Begins the action, and returns what ends it; `write` is the call it makes on `Data`. */
const ACTIONS: Array<{ name: string; write: unknown[]; begin: (t: ObjectTools) => unknown }> = [
  { name: "a dragged picture", write: ["moveDrawing", "Data", 0], begin: (t) => (move(t), () => t.drawings.onUp()) },
  { name: "a nudged picture", write: ["moveDrawing", "Data", 0], begin: (t) => (t.pick(PICTURE), t.drawings.handleKey(new KeyboardEvent("keydown", { key: "ArrowDown" })), () => new Promise((r) => setTimeout(r, 520))) },
  { name: "a chart's title", write: ["editChart", "Data", 1, { op: "set_chart_title", text: "New" }], begin: asks("chart-title-edit", "New") },
  { name: "an axis title", write: ["editChart", "Data", 1, { op: "set_axis_title", axis: "value", text: "New" }], begin: asks("chart-axis-value", "New") },
  { name: "a chart's data", write: ["editChart", "Data", 1, { op: "set_chart_series_range", series: 0, values: "B2:B9" }], begin: asks("chart-data", "B2:B9") },
  { name: "the pivot table dialog", write: ["createPivot"], begin: async (t) => (await t.create.open(), () => t.create.confirm(choice)) },
];
/** A box that stays open when it is refused. */
const BOXES: Array<{ name: string; write: unknown[]; row: number; begin: (t: ObjectTools) => unknown }> = [
  { name: "a comment", row: 1, write: ["editNote", "Data", 1, 1], begin: (t) => (t.cells.openComment(), () => t.cells.saveComment("New")) },
  { name: "a reply", row: 1, write: ["editNote", "Data", 1, 1], begin: (t) => (t.cells.openComment(), () => t.cells.sendReply("Yes")) },
  { name: "a resolved comment", row: 1, write: ["editNote", "Data", 1, 1], begin: (t) => (t.cells.openComment(), () => t.cells.setResolved(true)) },
  { name: "a deleted comment", row: 1, write: ["editNote", "Data", 1, 1], begin: (t) => (t.cells.openComment(), () => t.cells.deleteComment()) },
  { name: "a cell's link", row: 2, write: ["editNote", "Data", 2, 1], begin: (t) => (t.cells.openLinkBox(), () => t.cells.saveLink("https://example.com/c")) },
  { name: "a removed link", row: 2, write: ["editNote", "Data", 2, 1], begin: (t) => (t.cells.openLinkBox(), () => t.cells.removeLink()) },
];

async function begin(a: { begin: (t: ObjectTools) => unknown; row?: number }) {
  const t = await objectTools();
  if (a.row !== undefined) t.active.value = { row: a.row, col: 1 };
  const end = (await a.begin(t)) as () => unknown;
  return { t, end: async () => (await end(), flushPromises()) };
}

describe.each([...ACTIONS, ...BOXES])("$name", (a) => {
  it("is written on its sheet when another one is shown before OK", async () => {
    const { t, end } = await begin(a);
    await t.other();
    await end();
    expect(t.sent).toHaveLength(1);
    expect(t.sent[0].slice(0, a.write.length)).toEqual(a.write);
    if (a.write[0] === "createPivot") expect(t.sent[0][1]).toMatchObject({ source: "Data!A1:B10" });
  });

  it.each(["outside", "otherFile"] as const)("is refused with the notice when the file is another one before OK (%s)", async (change) => {
    const { t, end } = await begin(a);
    await t[change]();
    // A box over a cell closes with its file.
    const closed = change === "otherFile" && "row" in a;
    await end();
    expect(t.sent).toEqual([]);
    expect(t.keys()).toEqual(closed ? [] : ["canvas_edit_conflict"]);
  });
});

describe("a box after someone else's change", () => {
  it.each(BOXES)("$name stays open with its text, and every OK is refused", async (a) => {
    const { t, end } = await begin(a);
    await t.outside();
    await end();
    await end();
    expect(t.cells.dialog.value).not.toBeNull();
    expect([t.sent, t.keys()]).toEqual([[], ["canvas_edit_conflict", "canvas_edit_conflict"]]);
  });
});

describe("the link of a drawing", () => {
  const form = { mode: "url" as const, url: "https://example.com/z", sheet: "", cell: "", name: "", tooltip: "" };
  it.each(["save", "remove"] as const)("goes to its sheet, and the dialog says why it is refused (%s)", async (how) => {
    const act = (t: ObjectTools) => (how === "save" ? t.drawings.link.save(form) : t.drawings.link.remove());
    const one = await objectTools();
    one.drawings.link.open(SHAPE);
    await one.other();
    await act(one);
    expect(one.sent.map((c) => c.slice(0, 4))).toEqual([["setDrawingLink", "Data", 2, how === "save" ? { url: form.url } : null]]);
    for (const change of ["outside", "otherFile"] as const) {
      const t = await objectTools();
      t.drawings.link.open(SHAPE);
      await t[change]();
      expect(await act(t)).toBe(false);
      expect([t.sent, t.drawings.link.dialog.value?.error]).toEqual([[], "The file changed on disk and was read again"]);
    }
  });
});

describe("the field panel of a pivot table", () => {
  /** A held change waits until it is applied. */
  const held = async (): Promise<ObjectTools> => {
    const t = await objectTools();
    await t.fields.open("Data", "PT");
    t.fields.setDeferred(true);
    t.fields.change((s) => ({ ...s, totals: !s.totals }));
    return t;
  };
  it("writes a held change to its pivot when another sheet is shown", async () => {
    const t = await held();
    await t.other();
    expect(await t.fields.apply()).toBe(true);
    expect(t.sent.map((c) => c[0])).toEqual(["editPivot"]);
    expect(t.sent[0][1]).toMatchObject({ sheet: "Data", name: "PT" });
  });

  it("a change made while another write saves waits for it", async () => {
    const t = await objectTools();
    await t.fields.open("Data", "PT");
    t.editor.saving.value = true;
    t.fields.change((s) => ({ ...s, totals: !s.totals }));
    await new Promise((r) => setTimeout(r, 30));
    expect(t.sent).toEqual([]);
    t.editor.saving.value = false;
    await new Promise((r) => setTimeout(r, 30));
    expect([t.sent.map((c) => c[0]), t.keys()]).toEqual([["editPivot"], []]);
  });

  it("keeps a held arrangement after someone else's change, and writes it with the next update", async () => {
    const t = await held();
    await t.outside();
    await t.fields.apply();
    expect([t.fields.state.value?.totals, t.fields.deferred.value]).toEqual([false, true]);
    expect(await t.fields.apply()).toBe(true);
    expect(t.sent[0].slice(0, 2)).toMatchObject(["editPivot", { totals: false }]);
  });

  it.each(["outside", "otherFile"] as const)("refuses a held change with the notice when the file is another one (%s)", async (change) => {
    const t = await held();
    await t[change]();
    expect(await t.fields.apply()).toBe(false);
    expect([t.sent, t.keys()]).toEqual([[], ["canvas_edit_conflict"]]);
  });
});

describe("after this session moved the cells", () => {
  const moved = (t: ObjectTools) => t.editor.record({ sheet: "Data", cells: [], moves: ["Data"], replay: async () => true });
  it("no pivot table is made from the range of an open dialog", async () => {
    const t = await objectTools();
    await t.create.open();
    moved(t);
    expect(await t.create.confirm(choice)).toBe(false);
    expect([t.sent, t.keys()]).toEqual([[], ["canvas_cells_moved"]]);
  });

  it("an open comment box keeps its text and writes nothing; it follows a renamed sheet", async () => {
    const t = await objectTools();
    t.cells.openComment();
    t.editor.record({ sheet: "Data", cells: [], renamed: { from: "Data", to: "Sales" }, wide: true });
    await t.cells.saveComment("New");
    expect(t.sent.map((c) => c.slice(0, 2))).toEqual([["editNote", "Sales"]]);
    t.cells.openComment();
    moved(t);
    expect(await t.cells.saveComment("Again")).toBe(false);
    expect([t.sent.length, t.keys().at(-1), !!t.cells.dialog.value]).toEqual([1, "canvas_cells_moved", true]);
  });
});

describe("while another write saves", () => {
  it("an action that writes at once says so instead of being dropped", async () => {
    const t = await objectTools();
    t.pick(PICTURE);
    t.editor.saving.value = true;
    t.drawings.handleKey(new KeyboardEvent("keydown", { key: "Delete" }));
    await t.cells.clearContents();
    await t.pivot.refresh("PT");
    await t.create.open();
    t.cells.openComment();
    t.drawings.link.open(PICTURE);
    expect(t.keys()).toEqual(Array(6).fill("canvas_edit_busy_notice"));
    expect(t.sent).toEqual([]);
  });
});
