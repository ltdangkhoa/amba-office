// Find and replace, headless: the replace row's search takes the options, replace one replaces
// the active match and goes to the next, replace all is one write with its count (and the cap,
// skipped and none notes), one undo step per write, keys in the replace box, the gates.
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { EditStep } from "./editHistory.js";
import type { ReplaceResult, ReplaceTransport } from "./editTransport.js";
import { createCellFind, type FindBoxKey } from "./findCells.js";
import type { EditWriter } from "./pasteFlow.js";
import { createCellReplace, REPLACE_CAP, REPLACE_DEFAULT_OPTIONS, replaceOptionsKey, replaceScopeKey, replaceStatusOf, type CellReplaceOptions } from "./replaceCells.js";

const result = (over: Partial<ReplaceResult> = {}): ReplaceResult => ({ fileVersion: "v2", revisionId: "rev1", replaced: 3, skipped: 0, capped: false, recalculated: 0, ...over });

async function settle() {
  for (let i = 0; i < 12; i++) await Promise.resolve();
}

function key(k: string, over: Partial<FindBoxKey> = {}) {
  const e = { key: k, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, prevented: false, preventDefault: () => (e.prevented = true), ...over };
  return e;
}

const api = {
  replaceFind: vi.fn(),
  replace: vi.fn(),
  revertOwnerEdit: vi.fn(),
};

function setup(over: Partial<CellReplaceOptions> = {}) {
  let active = { row: 0, col: 0 };
  const gates = { editable: true, readOnly: false, editing: false, saving: false };
  const steps: EditStep[] = [];
  const send = vi.fn(async (call: (base: string) => Promise<unknown>) => {
    try {
      return await call("v1");
    } catch {
      return null;
    }
  });
  const record = vi.fn((s: EditStep) => void steps.push(s));
  const writer = { send, record } as unknown as EditWriter & { send: typeof send; record: typeof record };
  const closed = vi.fn();
  const transport = api as unknown as ReplaceTransport;
  const replace = createCellReplace({
    transport,
    writer,
    find: () => find,
    hasFile: () => true,
    sheetName: () => "S",
    locale: () => "vi",
    active: () => active,
    editable: () => gates.editable,
    readOnly: () => gates.readOnly,
    editing: () => gates.editing,
    saving: () => gates.saving,
    ...over,
  });
  const find = createCellFind({
    search: (q) => replace.search(q),
    scope: () => `S\u0000v1\u0000${replace.key()}`,
    active: () => active,
    go: (c) => (active = c),
    focusGrid: closed,
    onReplace: () => replace.show(),
    onClose: () => replace.close(),
  });
  // The options take part in find's scope: a change searches again (a host watches the key).
  let lastKey = replace.key();
  replace.onChange(() => {
    if (replace.key() !== lastKey) {
      lastKey = replace.key();
      find.rescope();
    }
  });
  return { find, replace, writer, steps, gates, closed, active: () => active, setActive: (c: { row: number; col: number }) => (active = c) };
}

async function opened(s: ReturnType<typeof setup>) {
  s.replace.show();
  s.find.setQuery("doanh");
  await settle();
}

describe("replace rules", () => {
  it("reports the cap first, then the skipped formulas, else the count", () => {
    expect(replaceStatusOf(result())).toEqual({ key: "canvas_replace_done", params: { n: 3 } });
    expect(replaceStatusOf(result({ replaced: 2, skipped: 1 }))).toEqual({ key: "canvas_replace_skipped", params: { n: 2, skipped: 1 } });
    expect(replaceStatusOf(result({ replaced: 10_000, skipped: 4, capped: true }))).toEqual({ key: "canvas_replace_capped", params: { n: 10_000, max: REPLACE_CAP } });
    expect(replaceStatusOf(result({ capped: true }), 50)).toEqual({ key: "canvas_replace_capped", params: { n: 3, max: 50 } });
  });

  it("keys the options, and is part of find's scope only while the row is open", () => {
    expect(REPLACE_DEFAULT_OPTIONS).toEqual({ matchCase: false, entireCell: false, lookIn: "formulas", within: "sheet" });
    expect(replaceOptionsKey(REPLACE_DEFAULT_OPTIONS)).toBe("false|false|formulas|sheet");
    expect(replaceOptionsKey({ matchCase: true, entireCell: true, lookIn: "values", within: "workbook" })).toBe("true|true|values|workbook");
    expect(replaceScopeKey({ open: false, options: REPLACE_DEFAULT_OPTIONS })).toBe("");
    expect(replaceScopeKey({ open: true, options: REPLACE_DEFAULT_OPTIONS })).toBe("false|false|formulas|sheet");
  });
});

describe("createCellReplace", () => {
  beforeEach(() => {
    api.replaceFind.mockReset().mockResolvedValue({ cells: [0, 0, 2, 1, 5, 3], total: 3, truncated: false });
    api.replace.mockReset().mockResolvedValue(result());
    api.revertOwnerEdit.mockReset().mockResolvedValue({ fileVersion: "v3", revisionId: "rev2" });
  });

  it("the replace key in the find box opens the row; the search takes the options (formulas by default)", async () => {
    const s = setup();
    const e = key("h", { ctrlKey: true });
    s.find.handleKey(e);
    expect(e.prevented).toBe(true);
    expect(s.replace.state().open).toBe(true);
    expect(s.find.state().shown).toBe(true);
    s.find.setQuery("doanh");
    await settle();
    expect(api.replaceFind).toHaveBeenLastCalledWith("S", "doanh", { matchCase: false, entireCell: false, lookIn: "formulas", within: "sheet" }, "vi");
    expect(s.find.matches()).toEqual([{ row: 0, col: 0 }, { row: 2, col: 1 }, { row: 5, col: 3 }]);
    expect(s.replace.state().total).toBe(3);
    s.replace.setOptions({ matchCase: true, entireCell: true, lookIn: "values", within: "workbook" });
    await settle();
    expect(api.replaceFind).toHaveBeenLastCalledWith("S", "doanh", { matchCase: true, entireCell: true, lookIn: "values", within: "workbook" }, "vi");
    // The same options again change nothing and search nothing.
    const calls = api.replaceFind.mock.calls.length;
    s.replace.setOptions({ matchCase: true });
    await settle();
    expect(api.replaceFind.mock.calls.length).toBe(calls);
  });

  it("replace one first goes to a match, then replaces the active match and goes to the next", async () => {
    const s = setup();
    await opened(s);
    s.replace.setReplacement("DT");
    // Not on a match yet: nothing is written, the next match is selected.
    s.setActive({ row: 1, col: 0 });
    await s.replace.replaceOne();
    expect(api.replace).not.toHaveBeenCalled();
    expect(s.active()).toEqual({ row: 2, col: 1 });
    // On a match: that one cell is replaced with the options, then the next match is selected.
    await s.replace.replaceOne();
    expect(api.replace).toHaveBeenCalledTimes(1);
    expect(api.replace).toHaveBeenLastCalledWith("S", "doanh", "DT", { matchCase: false, entireCell: false, lookIn: "formulas", within: "sheet" }, { row: 2, col: 1 }, "v1", "vi");
    expect(s.active()).toEqual({ row: 5, col: 3 });
    // A refused write does not move on.
    s.writer.send.mockResolvedValueOnce(null);
    await s.replace.replaceOne();
    expect(s.active()).toEqual({ row: 5, col: 3 });
  });

  it("replace all is one write for every match, with its count, and one undo step", async () => {
    const s = setup();
    await opened(s);
    s.replace.setReplacement("DT");
    await s.replace.replaceAll();
    expect(api.replace).toHaveBeenCalledTimes(1);
    expect(api.replace.mock.calls[0][4]).toBeNull();
    expect(s.replace.state().status).toEqual({ key: "canvas_replace_done", params: { n: 3 } });
    expect(s.steps).toHaveLength(1);
    const step = s.steps[0];
    expect(step).toMatchObject({ sheet: "S", cells: [] });
    // Undo reverts the revision; redo replaces again and keeps the new revision to revert.
    expect(await step.replay!("before")).toBe(true);
    expect(api.revertOwnerEdit).toHaveBeenCalledWith("rev1", "v1");
    api.replace.mockResolvedValueOnce(result({ revisionId: "rev9" }));
    expect(await step.replay!("after")).toBe(true);
    expect(await step.replay!("before")).toBe(true);
    expect(api.revertOwnerEdit).toHaveBeenLastCalledWith("rev9", "v1");
    // A redo that wrote nothing is not done.
    api.replace.mockResolvedValueOnce(result({ revisionId: null }));
    expect(await step.replay!("after")).toBe(false);
  });

  it("a redo reads both texts with the signs they were typed with", async () => {
    let locale = "vi";
    const s = setup({ locale: () => locale });
    await opened(s);
    s.replace.setReplacement("1.234");
    await s.replace.replaceAll();
    locale = "en";
    await s.steps[0].replay!("before");
    await s.steps[0].replay!("after");
    expect(api.replace.mock.calls.map((c) => c.at(-1))).toEqual(["vi", "vi"]);
  });

  it("says what was skipped and when the cap was hit; nothing written records no undo", async () => {
    const s = setup();
    await opened(s);
    api.replace.mockResolvedValueOnce(result({ replaced: 2, skipped: 1 }));
    await s.replace.replaceAll();
    expect(s.replace.state().status).toEqual({ key: "canvas_replace_skipped", params: { n: 2, skipped: 1 } });
    api.replace.mockResolvedValueOnce(result({ replaced: 10_000, capped: true }));
    await s.replace.replaceAll();
    expect(s.replace.state().status).toEqual({ key: "canvas_replace_capped", params: { n: 10_000, max: 10_000 } });
    s.writer.record.mockClear();
    api.replace.mockResolvedValueOnce(result({ replaced: 0, revisionId: null }));
    await s.replace.replaceAll();
    expect(s.replace.state().status).toEqual({ key: "canvas_replace_none" });
    expect(s.writer.record).not.toHaveBeenCalled();
  });

  it("the host's cap is a parameter: the capped status names it", async () => {
    const s = setup({ cap: 250_000 });
    await opened(s);
    api.replace.mockResolvedValueOnce(result({ replaced: 250_000, capped: true }));
    await s.replace.replaceAll();
    expect(s.replace.state().status).toEqual({ key: "canvas_replace_capped", params: { n: 250_000, max: 250_000 } });
  });

  it("a new query or new options clear the status; opening and closing clear it too", async () => {
    const s = setup();
    await opened(s);
    await s.replace.replaceAll();
    expect(s.replace.state().status).not.toBeNull();
    // The same query searched again keeps it.
    await s.replace.search("doanh");
    expect(s.replace.state().status).not.toBeNull();
    s.find.setQuery("thu");
    await settle();
    expect(s.replace.state().status).toBeNull();
    await s.replace.replaceAll();
    s.replace.setOptions({ lookIn: "values" });
    await settle();
    expect(s.replace.state().status).toBeNull();
    await s.replace.replaceAll();
    s.replace.close();
    expect(s.replace.state()).toMatchObject({ open: false, status: null });
    expect(s.replace.key()).toBe("");
  });

  it("is off while the file is busy, read only, being edited or saving; read only says so", async () => {
    const s = setup();
    await opened(s);
    s.gates.readOnly = true;
    expect(s.replace.canEdit()).toBe(false);
    await s.replace.replaceAll();
    await s.replace.replaceOne();
    expect(api.replace).not.toHaveBeenCalled();
    s.gates.readOnly = false;
    for (const g of ["editing", "saving", "editable"] as const) {
      const was = s.gates[g];
      s.gates[g] = !was;
      expect(s.replace.canEdit()).toBe(false);
      await s.replace.replaceAll();
      s.gates[g] = was;
    }
    expect(api.replace).not.toHaveBeenCalled();
    expect(s.replace.canEdit()).toBe(true);
    // An empty query writes nothing either.
    s.find.setQuery("  ");
    await s.replace.replaceAll();
    await s.replace.replaceOne();
    expect(api.replace).not.toHaveBeenCalled();
  });

  it("a grid that turned read-only while the matches were read reports the busy notice", async () => {
    const s = setup();
    await opened(s);
    // canEdit passed when replace one started; the grid is read-only by the time it writes.
    const port = { ...s.find, refresh: async () => void (s.gates.readOnly = true) };
    const r = createCellReplace({
      transport: api as unknown as ReplaceTransport,
      writer: s.writer,
      find: () => port,
      hasFile: () => true,
      sheetName: () => "S",
      locale: () => "vi",
      active: () => ({ row: 0, col: 0 }),
      editable: () => true,
      readOnly: () => s.gates.readOnly,
      editing: () => false,
      saving: () => false,
    });
    await r.replaceOne();
    expect(r.state().status).toEqual({ key: "canvas_edit_busy_notice" });
    expect(api.replace).not.toHaveBeenCalled();
  });

  it("searches nothing without a file or a sheet", async () => {
    for (const over of [{ hasFile: () => false }, { sheetName: () => undefined }]) {
      const s = setup(over);
      expect(await s.replace.search("x")).toEqual({ cells: [], truncated: false });
    }
    expect(api.replaceFind).not.toHaveBeenCalled();
  });

  it("Enter goes to the next match, Shift+Enter to the previous one, Escape closes the bar and gives the focus back", async () => {
    const s = setup();
    await opened(s);
    const focusGrid = vi.fn();
    const enter = key("Enter");
    expect(s.replace.handleKey(enter, focusGrid)).toBe(true);
    expect(enter.prevented).toBe(true);
    await settle();
    expect(s.active()).toEqual({ row: 2, col: 1 });
    s.replace.handleKey(key("Enter"), focusGrid);
    await settle();
    expect(s.active()).toEqual({ row: 5, col: 3 });
    s.replace.handleKey(key("Enter", { shiftKey: true }), focusGrid);
    await settle();
    expect(s.active()).toEqual({ row: 2, col: 1 });
    expect(s.replace.handleKey(key("a"), focusGrid)).toBe(false);
    expect(s.replace.handleKey(key("Escape"), focusGrid)).toBe(true);
    expect(s.replace.state().open).toBe(false);
    expect(s.find.state().shown).toBe(false);
    expect(focusGrid).toHaveBeenCalledTimes(1);
    expect(s.closed).toHaveBeenCalledTimes(1);
    // Escape in the find box closes the row too.
    s.replace.show();
    s.find.handleKey(key("Escape"));
    expect(s.replace.state().open).toBe(false);
    expect(s.closed).toHaveBeenCalledTimes(2);
  });

  it("announces every change until unsubscribed", () => {
    const s = setup();
    const seen: string[] = [];
    const off = s.replace.onChange((st) => seen.push(st.replacement));
    s.replace.setReplacement("a");
    s.replace.setReplacement("a");
    expect(seen).toEqual(["a"]);
    off();
    s.replace.setReplacement("b");
    expect(seen).toEqual(["a"]);
    expect(s.replace.options()).toEqual(REPLACE_DEFAULT_OPTIONS);
  });
});
