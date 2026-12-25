// The headless edit history over a fake transport: undo/redo order, the step limit, outside
// writes, every refusal's outcome, undo pressed during a save, and replayed steps.
import { describe, expect, it, vi } from "vitest";
import { BUSY_MS, createEditHistory, IDLE_WAIT_MS, UNDO_LIMIT, type EditHistoryOptions, type EditStep } from "./editHistory.js";
import { editErrorOf, type EditTransport, type SpreadsheetCellEditResult, type SpreadsheetCellInput } from "./editTransport.js";

/** A fake file: every accepted write bumps the version; `refuse` rejects the next call. */
function fakeTransport() {
  let n = 1;
  const calls: Array<{ op: "write" | "revert"; sheet?: string; cells?: SpreadsheetCellInput[]; id?: string; base: string }> = [];
  const t = {
    calls,
    refuse: null as unknown,
    hold: null as null | Promise<void>,
    version: () => `v${n}`,
    async writeCells(sheet: string, cells: SpreadsheetCellInput[], base: string): Promise<SpreadsheetCellEditResult> {
      calls.push({ op: "write", sheet, cells, base });
      if (t.hold) await t.hold;
      if (t.refuse) {
        const e = t.refuse;
        t.refuse = null;
        throw e;
      }
      n += 1;
      return { fileVersion: `v${n}`, revisionId: `r${n}`, cells: cells.map((c) => ({ ...c, previous: "" })), recalculated: 0 };
    },
    async revertOwnerEdit(id: string, base: string) {
      calls.push({ op: "revert", id, base });
      n += 1;
      return { fileVersion: `v${n}`, revisionId: `r${n}` };
    },
  };
  return t;
}

function setup(over: Partial<EditHistoryOptions> = {}) {
  const transport = fakeTransport();
  let layout: string | undefined = "v1";
  let now = 1000;
  const timers: Array<{ at: number; fn: () => void; live: boolean }> = [];
  const notices: Array<[string, Record<string, string | number> | undefined]> = [];
  const selected: Array<Array<{ row: number; col: number }>> = [];
  const edited: Array<{ sheet: string; row: number; col: number; value: string }> = [];
  const reload = vi.fn();
  const h = createEditHistory({
    transport: transport as EditTransport,
    fileVersion: () => layout,
    sheetName: () => "S",
    reload,
    notify: (k, p) => notices.push([k, p]),
    selectCells: (c) => selected.push(c),
    onEdited: (e) => edited.push(e),
    clock: () => now,
    setTimer: (fn, ms) => {
      // The end of a write's turn comes by itself.
      if (!ms) return setTimeout(fn, 0);
      const t = { at: now + ms, fn, live: true };
      timers.push(t);
      return t;
    },
    clearTimer: (t) => ((t as { live: boolean }).live = false),
    ...over,
  });
  /** Moves the fake clock, running the timers that come due. */
  const advance = (ms: number) => {
    now += ms;
    for (const t of timers) if (t.live && t.at <= now) (t.live = false), t.fn();
  };
  /** The layout reloaded to `v` (the host then reports the change). */
  const relayout = (v: string | undefined) => {
    const prev = layout;
    layout = v;
    h.fileVersionChanged(v, prev);
  };
  return { h, transport, notices, selected, edited, reload, advance, relayout };
}

const cellStep = (row: number, before: string, after: string, extra: Partial<EditStep> = {}): EditStep => ({
  sheet: "S",
  cells: [{ row, col: 0, before, after }],
  ...extra,
});

describe("undo and redo", () => {
  it("undo writes the last step's inputs before, redo its inputs after, in stack order", async () => {
    const { h, transport, notices, selected, edited } = setup();
    h.record(cellStep(0, "a", "A"));
    h.record(cellStep(1, "b", "B"));
    await h.undo();
    await h.undo();
    expect(transport.calls.map((c) => c.cells![0])).toEqual([
      { row: 1, col: 0, value: "b" },
      { row: 0, col: 0, value: "a" },
    ]);
    expect(h.state().undoStack).toHaveLength(0);
    expect(h.state().redoStack.map((s) => s.cells[0].row)).toEqual([1, 0]);
    await h.redo();
    expect(transport.calls[2].cells).toEqual([{ row: 0, col: 0, value: "A" }]);
    expect(h.state().undoStack.map((s) => s.cells[0].row)).toEqual([0]);
    expect(h.state().redoStack.map((s) => s.cells[0].row)).toEqual([1]);
    expect(notices.map((n) => n[0])).toEqual(["canvas_edit_undone", "canvas_edit_undone", "canvas_edit_redone"]);
    expect(selected).toEqual([[{ row: 1, col: 0 }], [{ row: 0, col: 0 }], [{ row: 0, col: 0 }]]);
    expect(edited.at(-1)).toEqual({ sheet: "S", row: 0, col: 0, value: "A" });
  });

  it("each write is based on the version our own last write produced", async () => {
    const { h, transport } = setup();
    h.record(cellStep(0, "a", "A"));
    h.record(cellStep(1, "b", "B"));
    await h.undo();
    await h.undo();
    expect(transport.calls.map((c) => c.base)).toEqual(["v1", "v2"]);
  });

  it("undo sets the number format back with the input before; redo sends no format", async () => {
    const { h, transport } = setup();
    h.record({ sheet: "S", cells: [{ row: 0, col: 0, before: "5", after: "1/2", beforeFormat: "General" }] });
    await h.undo();
    await h.redo();
    expect(transport.calls[0].cells).toEqual([{ row: 0, col: 0, value: "5", format: "General" }]);
    expect(transport.calls[1].cells).toEqual([{ row: 0, col: 0, value: "1/2" }]);
  });

  it("a new step clears redo; an empty stack does nothing", async () => {
    const { h, transport } = setup();
    await h.undo();
    await h.redo();
    expect(transport.calls).toHaveLength(0);
    h.record(cellStep(0, "a", "A"));
    await h.undo();
    expect(h.state().redoStack).toHaveLength(1);
    h.record(cellStep(1, "b", "B"));
    expect(h.state().redoStack).toHaveLength(0);
  });

  it("keeps at most UNDO_LIMIT steps, dropping the oldest", () => {
    const { h } = setup();
    for (let i = 0; i <= UNDO_LIMIT; i++) h.record(cellStep(i, "", "x"));
    expect(UNDO_LIMIT).toBe(100);
    expect(h.state().undoStack).toHaveLength(UNDO_LIMIT);
    expect(h.state().undoStack[0].cells[0].row).toBe(1);
  });

  it("a step on another sheet is written but the selection is left alone", async () => {
    const preview = vi.fn(() => ({ settle: vi.fn(), drop: vi.fn() }));
    const { h, selected, transport } = setup({ preview });
    h.record({ sheet: "Other", cells: [{ row: 0, col: 0, before: "a", after: "A" }] });
    await h.undo();
    expect(transport.calls[0].sheet).toBe("Other");
    expect(selected).toEqual([]);
    expect(preview).not.toHaveBeenCalled();
    expect(h.state().redoStack).toHaveLength(1);
  });

  it("the state is a new object on every change and listeners hear each one", () => {
    const { h } = setup();
    const seen: number[] = [];
    const off = h.onChange((s) => seen.push(s.undoStack.length));
    const before = h.state();
    h.record(cellStep(0, "", "x"));
    expect(h.state()).not.toBe(before);
    expect(before.undoStack).toHaveLength(0);
    off();
    h.record(cellStep(1, "", "x"));
    expect(seen).toEqual([1]);
  });
});

describe("outside writes", () => {
  it("an outside write clears undo and redo", () => {
    const { h, relayout } = setup();
    h.record(cellStep(0, "a", "A"));
    relayout("v9");
    expect(h.state().undoStack).toHaveLength(0);
    expect(h.state().redoStack).toHaveLength(0);
  });

  it("the grid's own write keeps the history when the layout reloads to it", async () => {
    const { h, relayout } = setup();
    await h.send(async () => ({ fileVersion: "v2" }));
    h.record(cellStep(0, "a", "A"));
    relayout("v2");
    expect(h.state().undoStack).toHaveLength(1);
  });

  it("a first layout (no previous version) does not clear", () => {
    const { h, relayout } = setup();
    h.record(cellStep(0, "a", "A"));
    h.fileVersionChanged("v1", undefined);
    relayout("v1");
    expect(h.state().undoStack).toHaveLength(1);
  });

  it("the base version falls back to the layout once the layout moves past our write", async () => {
    const { h, relayout } = setup();
    await h.send(async () => ({ fileVersion: "v2" }));
    expect(h.baseVersion()).toBe("v2");
    relayout("v5");
    expect(h.baseVersion()).toBe("v5");
  });
});

describe("refusals", () => {
  const preview = () => ({ settle: vi.fn(), drop: vi.fn() });

  it("conflict: history cleared, notice, reload, preview dropped, own version forgotten", async () => {
    const { h, notices, reload } = setup();
    await h.send(async () => ({ fileVersion: "v2" }));
    reload.mockClear();
    h.record(cellStep(0, "a", "A"));
    const p = preview();
    const res = await h.send(() => Promise.reject({ kind: "conflict", message: "stale", currentVersion: "v7" }), p);
    expect(res).toBeNull();
    expect(p.drop).toHaveBeenCalled();
    expect(p.settle).not.toHaveBeenCalled();
    expect(h.state().undoStack).toHaveLength(0);
    expect(notices.at(-1)).toEqual(["canvas_edit_conflict", undefined]);
    expect(reload).toHaveBeenCalledTimes(1);
    expect(h.baseVersion()).toBe("v1");
  });

  it("busy: read-only for BUSY_MS (undo does nothing meanwhile), then writable again", async () => {
    const { h, notices, advance, transport } = setup();
    h.record(cellStep(0, "a", "A"));
    await h.send(() => Promise.reject({ kind: "busy", message: "agent" }));
    expect(notices.at(-1)).toEqual(["canvas_edit_busy_notice", undefined]);
    expect(h.readOnly()).toBe(true);
    expect(h.state().undoStack).toHaveLength(1);
    await h.undo();
    expect(transport.calls).toHaveLength(0);
    advance(BUSY_MS);
    expect(h.readOnly()).toBe(true);
    advance(10);
    expect(h.readOnly()).toBe(false);
    await h.undo();
    expect(transport.calls).toHaveLength(1);
  });

  it("a second busy refusal restarts the read-only time", async () => {
    const { h, advance } = setup();
    await h.send(() => Promise.reject({ kind: "busy", message: "agent" }));
    advance(BUSY_MS - 1000);
    await h.send(() => Promise.reject({ kind: "busy", message: "agent" }));
    advance(1010);
    expect(h.readOnly()).toBe(true);
    advance(BUSY_MS);
    expect(h.readOnly()).toBe(false);
  });

  it("the host's own block makes it read-only", async () => {
    let blocked = true;
    const { h, transport } = setup({ blocked: () => blocked });
    h.record(cellStep(0, "a", "A"));
    await h.undo();
    expect(transport.calls).toHaveLength(0);
    blocked = false;
    expect(h.readOnly()).toBe(false);
  });

  it("invalid with a binary refusal code: the format notice with the message", async () => {
    const { h, notices } = setup({ isFormatRefusal: (m) => m.startsWith("xls_") });
    await h.send(() => Promise.reject({ kind: "invalid", message: "xls_edit_unsupported: x" }));
    expect(notices.at(-1)).toEqual(["canvas_xls_refused", { code: "xls_edit_unsupported: x" }]);
  });

  it("invalid shown by the caller: no notice; not shown: the failure notice", async () => {
    const { h, notices } = setup();
    const refused = vi.fn((m: string) => m === "mine");
    await h.send(() => Promise.reject({ kind: "invalid", message: "mine" }), undefined, refused);
    expect(notices).toEqual([]);
    const coded = { kind: "invalid", message: "mine", code: "no_rows", params: {} };
    await h.send(() => Promise.reject(coded), undefined, refused);
    expect(refused).toHaveBeenLastCalledWith("mine", coded);
    await h.send(() => Promise.reject({ kind: "invalid", message: "other" }), undefined, refused);
    expect(notices).toEqual([["canvas_edit_failed", { error: "other" }]]);
  });

  it("the caller's text is only for invalid refusals", async () => {
    const { h, notices } = setup();
    const refused = vi.fn(() => true);
    await h.send(() => Promise.reject({ kind: "failed", message: "disk" }), undefined, refused);
    expect(refused).not.toHaveBeenCalled();
    expect(notices).toEqual([["canvas_edit_failed", { error: "disk" }]]);
  });

  it("package_too_large: the short notice, whatever the kind", async () => {
    const { h, notices } = setup();
    await h.send(() => Promise.reject({ kind: "failed", message: "engine: package_too_large (300 MB)" }));
    await h.send(() => Promise.reject({ kind: "invalid", message: "package_too_large" }));
    expect(notices).toEqual([
      ["canvas_edit_too_large", undefined],
      ["canvas_edit_too_large", undefined],
    ]);
  });

  it("a thrown error is a failure with its message", async () => {
    const { h, notices } = setup();
    await h.send(() => Promise.reject(new Error("boom")));
    await h.send(() => Promise.reject("plain"));
    expect(notices).toEqual([
      ["canvas_edit_failed", { error: "boom" }],
      ["canvas_edit_failed", { error: "plain" }],
    ]);
    expect(editErrorOf({ kind: "busy", message: "m" })).toEqual({ kind: "busy", message: "m" });
  });

  it("no file version (or nothing to write to): a failure notice, no call, preview dropped", async () => {
    const t = setup({ fileVersion: () => undefined });
    const p = preview();
    const call = vi.fn();
    expect(await t.h.send(call, p)).toBeNull();
    expect(await t.h.write("S", [{ row: 0, col: 0, value: "x" }])).toBeNull();
    expect(call).not.toHaveBeenCalled();
    expect(p.drop).toHaveBeenCalled();
    expect(t.notices).toEqual([
      ["canvas_edit_failed", { error: "no file version" }],
      ["canvas_edit_failed", { error: "no file version" }],
    ]);
    const u = setup({ canWrite: () => false });
    expect(await u.h.write("S", [{ row: 0, col: 0, value: "x" }])).toBeNull();
    expect(u.transport.calls).toHaveLength(0);
  });

  it("a refused undo keeps the step where it was", async () => {
    const { h, transport } = setup();
    h.record(cellStep(0, "a", "A"));
    transport.refuse = { kind: "failed", message: "disk" };
    await h.undo();
    expect(h.state().undoStack).toHaveLength(1);
    expect(h.state().redoStack).toHaveLength(0);
  });
});

describe("writes", () => {
  it("a write on the sheet shown is previewed and settled on the new version, then reloads", async () => {
    const settle = vi.fn();
    const shown = vi.fn(() => ({ settle, drop: vi.fn() }));
    const { h, reload } = setup({ preview: shown });
    const res = await h.write("S", [{ row: 2, col: 3, value: "7" }]);
    expect(shown).toHaveBeenCalledWith([{ row: 2, col: 3, value: "7" }]);
    expect(settle).toHaveBeenCalledWith(res!.fileVersion);
    expect(reload).toHaveBeenCalledTimes(1);
    await h.write("Other", [{ row: 0, col: 0, value: "1" }]);
    expect(shown).toHaveBeenCalledTimes(1);
  });

  it("revert goes through the transport with the base version", async () => {
    const { h, transport } = setup();
    const res = await h.revert("r1");
    expect(transport.calls).toEqual([{ op: "revert", id: "r1", base: "v1" }]);
    expect(res?.fileVersion).toBe("v2");
  });

  it("saving is true while a write is in flight", async () => {
    const { h } = setup();
    let land!: (v: { fileVersion: string }) => void;
    const p = h.send(() => new Promise<{ fileVersion: string }>((r) => (land = r)));
    expect(h.state().saving).toBe(true);
    land({ fileVersion: "v2" });
    await p;
    expect(h.state().saving).toBe(false);
  });
});

describe("undo pressed during a save", () => {
  /** A write that answers when `land` is called and records its step, as every writer does. */
  function slowWrite(h: ReturnType<typeof setup>["h"], name: string, undone: string[]) {
    let land!: () => void;
    const done = (async () => {
      const res = await h.send(() => new Promise<{ fileVersion: string }>((r) => (land = () => r({ fileVersion: `v-${name}` }))));
      if (res) h.record({ sheet: "S", cells: [], replay: async () => (undone.push(name), true) });
    })();
    return { land: () => land(), done };
  }
  const own = (name: string, undone: string[]): EditStep => ({ sheet: "S", cells: [], replay: async () => (undone.push(name), true) });

  it("undoes that write once it lands, not the step before it", async () => {
    const { h } = setup();
    const undone: string[] = [];
    h.record(own("before", undone));
    const w = slowWrite(h, "own", undone);
    const pressed = h.undo();
    await Promise.resolve();
    expect(undone).toEqual([]);
    w.land();
    await pressed;
    expect(undone).toEqual(["own"]);
    expect(h.state().undoStack).toHaveLength(1);
    expect(h.state().redoStack).toHaveLength(1);
  });

  it("a paste runs and typed cells wait: two presses undo the two cells, the last one first", async () => {
    const { h, transport } = setup();
    const undone: string[] = [];
    const paste = slowWrite(h, "paste", undone);
    const cell = (row: number) =>
      h.queueCommit(async () => {
        await h.write("S", [{ row, col: 0, value: "x" }]);
        h.record(own(`cell ${row}`, undone));
        return false;
      });
    void cell(1);
    void cell(2);
    const presses = [h.undo(), h.undo()];
    await Promise.resolve();
    expect(transport.calls).toHaveLength(0);
    paste.land();
    await Promise.all(presses);
    expect(undone).toEqual(["cell 2", "cell 1"]);
    expect(h.state().undoStack).toHaveLength(1);
    await h.undo();
    expect(undone).toEqual(["cell 2", "cell 1", "paste"]);
  });

  it("a write that records no step, because nothing changed: undo pressed meanwhile takes none before it", async () => {
    for (const pressedAt of ["while it runs", "just answered"]) {
      const { h } = setup();
      const undone: string[] = [];
      h.record(own("before", undone));
      let land!: (v: { fileVersion: string }) => void;
      const written = h.send(() => new Promise<{ fileVersion: string }>((r) => (land = r)));
      let pressed = pressedAt === "while it runs" ? h.undo() : null;
      land({ fileVersion: "v2" });
      await written;
      pressed ??= h.undo();
      await pressed;
      expect(undone, pressedAt).toEqual([]);
      // Pressed afterwards it is about the step before.
      await h.undo();
      expect(undone, pressedAt).toEqual(["before"]);
    }
  });

  it("a command that was saving and wrote nothing counts as one too; one that recorded its step does not", async () => {
    const { h } = setup();
    const undone: string[] = [];
    h.record(own("before", undone));
    h.setSaving(true);
    let pressed = h.undo();
    h.setSaving(false);
    await pressed;
    expect(undone).toEqual([]);
    h.setSaving(true);
    pressed = h.undo();
    h.record(own("own", undone));
    h.setSaving(false);
    await pressed;
    expect(undone).toEqual(["own"]);
  });

  it("nothing is undone once the grid is closed or shows another file", async () => {
    for (const how of ["closed", "other file"]) {
      let closed = false;
      const { h } = setup({ closed: () => closed });
      const undone: string[] = [];
      h.record(own("before", undone));
      const w = slowWrite(h, "own", undone);
      const pressed = h.undo();
      if (how === "closed") closed = true;
      else h.clearHistory();
      w.land();
      await pressed;
      expect(undone, how).toEqual([]);
    }
  });

  it("a command that reads before it writes is waited for; when it writes nothing, nothing is undone", async () => {
    const { h } = setup();
    const undone: string[] = [];
    h.record(own("before", undone));
    const end = h.hold();
    const first = h.undo();
    h.record(own("own", undone));
    end();
    await first;
    expect(undone).toEqual(["own"]);
    const refused = h.hold();
    const second = h.undo();
    refused(true);
    await second;
    expect(undone).toEqual(["own"]);
  });

  const pause = () => new Promise((r) => setTimeout(r, 0));

  it("a command that never ends stops holding undo after the wait limit, as one that wrote nothing", async () => {
    const { h, advance } = setup();
    const undone: string[] = [];
    h.record(own("before", undone));
    const end = h.hold();
    advance(IDLE_WAIT_MS - 1);
    const first = h.undo();
    await pause();
    expect(undone).toEqual([]);
    advance(1);
    await first;
    expect([undone, h.replaying()]).toEqual([[], false]);
    await h.undo();
    expect(undone).toEqual(["before"]);
    // Its late end changes nothing.
    h.record(own("next", undone));
    const later = h.hold();
    end(true);
    const second = h.undo();
    await pause();
    expect(undone).toEqual(["before"]);
    later();
    await second;
    expect(undone).toEqual(["before", "next"]);
  });

  it("a host step marked as saving (a sort being planned) holds an undo until its write lands", async () => {
    const { h, transport } = setup();
    h.record(cellStep(0, "a", "A"));
    h.setSaving(true);
    const undone = h.undo();
    await Promise.resolve();
    // The plan ends and the write starts in the same turn: the undo keeps waiting.
    h.setSaving(false);
    let land!: (v: { fileVersion: string }) => void;
    const sorting = h.send(() => new Promise<{ fileVersion: string }>((r) => (land = r)));
    await Promise.resolve();
    expect(transport.calls).toHaveLength(0);
    land({ fileVersion: "v2" });
    await sorting;
    h.record(cellStep(1, "b", "B"));
    await undone;
    expect(transport.calls.map((c) => c.base)).toEqual(["v2"]);
  });

  it("pressed twice in a row, it undoes the last two steps, each once", async () => {
    const { h } = setup();
    const undone: string[] = [];
    for (const name of ["a", "b"]) {
      h.record({
        sheet: "S",
        cells: [],
        replay: async () => {
          const res = await h.send(async () => (undone.push(name), { fileVersion: `v-${name}` }));
          return !!res;
        },
      });
    }
    await Promise.all([h.undo(), h.undo()]);
    expect(undone).toEqual(["b", "a"]);
    expect(h.state().undoStack).toHaveLength(0);
    expect(h.state().redoStack).toHaveLength(2);
  });

  it("36 presses, and as many to redo behind them: each runs, though nothing is saved for a moment between two", async () => {
    const N = 36;
    const { h, transport, relayout } = setup();
    for (let i = 0; i < N; i++) h.record(cellStep(i, `before ${i}`, `after ${i}`));
    /** Moments that look like the end while steps are still to come. */
    let gaps = 0;
    h.onChange((s) => {
      if (!s.saving && s.commits === 0 && h.replaying() && s.undoStack.length > 0) gaps++;
    });
    transport.hold = new Promise((r) => setTimeout(r, 1));
    const all = [...Array.from({ length: N }, () => h.undo()), ...Array.from({ length: N }, () => h.redo())];
    /** The layout follows some of the writes, late. */
    const timer = setInterval(() => relayout(transport.version()), 1);
    await Promise.all(all);
    clearInterval(timer);
    expect(gaps).toBeGreaterThanOrEqual(N - 1);
    const rows = Array.from({ length: N }, (_, i) => i);
    const values = transport.calls.map((c) => c.cells![0].value);
    expect(values).toEqual([...[...rows].reverse().map((i) => `before ${i}`), ...rows.map((i) => `after ${i}`)]);
    expect([h.state().undoStack.length, h.state().redoStack.length]).toEqual([N, 0]);
  });

  it("a press that comes in such a moment waits behind those before it", async () => {
    const { h, transport } = setup();
    for (let i = 0; i < 6; i++) h.record(cellStep(i, `before ${i}`, `after ${i}`));
    const later: Promise<void>[] = [];
    h.onChange((s) => {
      if (!s.saving && h.replaying() && s.undoStack.length === 3 && !later.length) later.push(h.redo(), h.redo());
    });
    await Promise.all(Array.from({ length: 6 }, () => h.undo()));
    await Promise.all(later);
    expect(later).toHaveLength(2);
    expect(transport.calls.map((c) => c.cells![0].value)).toEqual([5, 4, 3, 2, 1, 0].map((i) => `before ${i}`).concat("after 0", "after 1"));
    expect([h.state().undoStack.length, h.state().redoStack.length]).toEqual([2, 4]);
  });

  it("gives up after IDLE_WAIT_MS", async () => {
    const { h, advance } = setup();
    const replay = vi.fn(async () => true);
    h.record({ sheet: "S", cells: [], replay });
    void h.send(() => new Promise<{ fileVersion: string }>(() => {}));
    const undone = h.undo();
    advance(IDLE_WAIT_MS - 1);
    await Promise.resolve();
    advance(1);
    await undone;
    expect(replay).not.toHaveBeenCalled();
    expect(h.state().undoStack).toHaveLength(1);
  });
});

describe("quick writes", () => {
  it("a reload that lands on an earlier write of ours changes neither the base version nor the undo steps", async () => {
    const { h, relayout } = setup();
    await h.send(async () => ({ fileVersion: "v2" }));
    h.record(cellStep(0, "a", "A"));
    let land!: (v: { fileVersion: string }) => void;
    const second = h.send(() => new Promise<{ fileVersion: string }>((r) => (land = r)));
    relayout("v2");
    land({ fileVersion: "v3" });
    await second;
    h.record(cellStep(1, "b", "B"));
    expect(h.baseVersion()).toBe("v3");
    expect(h.layoutBehind()).toBe(true);
    relayout("v3");
    expect(h.layoutBehind()).toBe(false);
    expect(h.state().undoStack).toHaveLength(2);
  });

  it("a version shown during a write is judged when the write answers", async () => {
    for (const [seen, steps] of [["v2", 1], ["v9", 0]] as const) {
      const { h, relayout } = setup();
      h.record(cellStep(0, "a", "A"));
      let land!: (v: { fileVersion: string }) => void;
      const write = h.send(() => new Promise<{ fileVersion: string }>((r) => (land = r)));
      relayout(seen);
      expect(h.state().undoStack).toHaveLength(1);
      land({ fileVersion: "v2" });
      await write;
      expect(h.state().undoStack).toHaveLength(steps);
    }
  });

  it("a queued commit waits for the one before it and for a host step, an undo for all of them", async () => {
    const { h, transport } = setup();
    h.record(cellStep(0, "a", "A"));
    const order: string[] = [];
    let end!: () => void;
    const first = h.queueCommit(async () => {
      order.push("first");
      await new Promise<void>((r) => (end = r));
      return false;
    });
    const second = h.queueCommit(async () => (order.push("second"), false));
    const undone = h.undo();
    expect(order).toEqual(["first"]);
    h.setSaving(true);
    end();
    expect(await first).toBe("ran");
    await new Promise((r) => setTimeout(r, 0));
    expect(order).toEqual(["first"]);
    expect(h.state().commits).toBe(1);
    h.record(cellStep(1, "b", "B"));
    h.setSaving(false);
    expect(await second).toBe("ran");
    expect(transport.calls).toHaveLength(0);
    await undone;
    expect(transport.calls).toHaveLength(1);
    expect(h.state().commits).toBe(0);
  });
});

describe("commits waiting for a reload", () => {
  it("the state says so until the layout lands, and not while a commit runs", async () => {
    const { h, relayout } = setup();
    const during: boolean[] = [];
    let second = false;
    const first = h.queueCommit(async () => {
      await h.send(async () => ({ fileVersion: "v2" }));
      // Where a table write of this commit starts, with the next commit queued.
      during.push(h.state().waiting);
      return true;
    });
    const next = h.queueCommit(async () => {
      second = true;
      during.push(h.state().waiting);
      return false;
    });
    expect(h.state().waiting).toBe(false);
    await first;
    await new Promise((r) => setTimeout(r, 0));
    expect(second).toBe(false);
    expect(h.state()).toMatchObject({ saving: false, waiting: true, commits: 1 });
    relayout("v2");
    await next;
    expect(during).toEqual([false, false]);
    await new Promise((r) => setTimeout(r, 0));
    expect(h.state()).toMatchObject({ waiting: false, commits: 0 });
  });

  it("a conflict stops them: given back after the reload, or when it does not land in time", async () => {
    for (const lands of [true, false]) {
      const { h, transport, advance, relayout } = setup();
      const ran = vi.fn(async () => false);
      transport.refuse = { kind: "conflict", message: "changed" };
      const first = h.queueCommit(async () => (await h.write("S", [{ row: 0, col: 0, value: "a" }]), false));
      const rest = [h.queueCommit(ran), h.queueCommit(ran)];
      await first;
      await new Promise((r) => setTimeout(r, 0));
      expect(h.stopped()).toBe(true);
      expect(h.state().waiting).toBe(true);
      if (lands) relayout("v9");
      else advance(IDLE_WAIT_MS);
      expect(await Promise.all(rest)).toEqual(["conflict", "conflict"]);
      expect(ran).not.toHaveBeenCalled();
      expect(h.stopped()).toBe(false);
      expect(h.state()).toMatchObject({ waiting: false, commits: 0 });
      expect(await h.queueCommit(ran)).toBe("ran");
    }
  });

  it("one that starts at once never waits", async () => {
    const { h } = setup();
    const seen: boolean[] = [];
    h.onChange((s) => seen.push(s.waiting));
    await h.queueCommit(async () => false);
    expect(seen).not.toContain(true);
  });
});

describe("replayed steps", () => {
  it("a custom replay writes each side; false keeps the step", async () => {
    const { h, transport, notices, selected } = setup();
    const ok = [true, false, true];
    const replay = vi.fn(async () => ok.shift()!);
    h.record({ sheet: "S", cells: [{ row: 4, col: 1, before: "", after: "x" }], replay });
    await h.undo();
    expect(h.state().redoStack).toHaveLength(1);
    await h.redo();
    expect(h.state().redoStack).toHaveLength(1);
    await h.redo();
    expect(h.state().undoStack).toHaveLength(1);
    expect(replay.mock.calls.map((c) => (c as unknown[])[0])).toEqual(["before", "after", "after"]);
    expect(transport.calls).toHaveLength(0);
    expect(notices.map((n) => n[0])).toEqual(["canvas_edit_undone", "canvas_edit_redone"]);
    expect(selected).toEqual([[{ row: 4, col: 1 }], [{ row: 4, col: 1 }]]);
  });

  it("a resize step goes to the host's replayResize; without one nothing moves", async () => {
    const resize = { cols: [{ col: 0, before: 8, after: 20 }], rows: [] };
    const replayResize = vi.fn(async () => true);
    const { h, selected, notices } = setup({ replayResize });
    h.record({ sheet: "S", cells: [], resize });
    await h.undo();
    expect(replayResize).toHaveBeenCalledWith("S", resize, "before");
    expect(h.state().redoStack).toHaveLength(1);
    expect(selected).toEqual([]);
    expect(notices.map((n) => n[0])).toEqual(["canvas_edit_undone"]);

    const t = setup();
    t.h.record({ sheet: "S", cells: [], resize });
    await t.h.undo();
    expect(t.h.state().undoStack).toHaveLength(1);
    expect(t.notices).toEqual([]);
  });
});
