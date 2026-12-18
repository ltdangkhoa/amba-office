// The cell actions, headless, over a fake file and a real edit history: clear contents, the note
// box (save, delete, reply, resolve, reopen), the link box (save, invalid, remove), following a
// link, the corners and the popover, the menu entries, the keys, binary refusals and the reads.
import { describe, expect, it } from "vitest";
import type { Box, CellRect, ViewState } from "../grid/geometry.js";
import { cellActionKey, commentAt, createCellActions, linkAt, linkTarget, noteCorners, notePopover, threadText, type CellActionsOptions, type NoteGeometry } from "./cellActions.js";
import { createEditHistory } from "./editHistory.js";
import { binaryEditOff, type CellActionsTransport, type SpreadsheetCellComment, type SpreadsheetCellLink, type SpreadsheetNoteEdit, type SpreadsheetSheetNotes } from "./editTransport.js";
import type { SpreadsheetArea } from "./pasteTypes.js";

const rect = (firstRow: number, firstCol: number, lastRow = firstRow, lastCol = firstCol) => ({ firstRow, firstCol, lastRow, lastCol });
const key = (k: string, mods: Partial<{ ctrlKey: boolean; metaKey: boolean; shiftKey: boolean; altKey: boolean }> = {}) => ({ key: k, ctrlKey: false, metaKey: false, shiftKey: false, altKey: false, ...mods });
const tick = async (n = 4) => {
  for (let i = 0; i < n; i++) await new Promise((r) => setTimeout(r, 0));
};

function note(row: number, col: number, over: Partial<SpreadsheetCellComment> = {}): SpreadsheetCellComment {
  return { place: `KQKD!${String.fromCharCode(65 + col)}${row + 1}`, author: "Lan", text: "check this", at: null, byAgent: false, done: false, replies: [], row, col, ...over };
}
function link(row: number, col: number, over: Partial<SpreadsheetCellLink> = {}): SpreadsheetCellLink {
  return { row, col, lastRow: row, lastCol: col, url: null, location: null, tooltip: null, ...over };
}

/** A fake file: every accepted write bumps the version and keeps a revision. */
function setup(over: Partial<CellActionsOptions> = {}) {
  let version = 1;
  const calls = {
    reads: [] as string[],
    edits: [] as Array<[string, number, number, SpreadsheetNoteEdit, string]>,
    clears: [] as Array<[string, SpreadsheetArea[], string]>,
    reverts: [] as Array<[string, string]>,
  };
  const f = {
    refuse: null as unknown,
    revision: true,
    notes: { comments: [note(1, 1)], links: [link(2, 2, { url: "https://example.com" }), link(3, 0, { lastCol: 2, location: "Other!B5" })] } as SpreadsheetSheetNotes,
    readFails: false,
  };
  const bump = () => {
    if (f.refuse) {
      const e = f.refuse;
      f.refuse = null;
      throw e;
    }
    version++;
    return { fileVersion: `v${version}`, revisionId: f.revision ? `rev${version - 1}` : null, recalculated: 0 };
  };
  const transport: CellActionsTransport & { writeCells(): Promise<never> } = {
    async writeCells(): Promise<never> {
      throw new Error("not used");
    },
    async readNotes(sheet) {
      calls.reads.push(sheet);
      if (f.readFails) throw new Error("gone");
      return f.notes;
    },
    async editNote(sheet, row, col, edit, base) {
      calls.edits.push([sheet, row, col, edit, base]);
      return bump();
    },
    async clearContents(sheet, areas, base) {
      calls.clears.push([sheet, areas, base]);
      return bump();
    },
    async revertOwnerEdit(id, base) {
      calls.reverts.push([id, base]);
      version++;
      return { fileVersion: `v${version}`, revisionId: `undo${version}` };
    },
  };
  const historyNotices: string[] = [];
  const history = createEditHistory({ transport, fileVersion: () => "v1", sheetName: () => "KQKD", reload: () => {}, notify: (k, p) => historyNotices.push(p?.error ? `${k}: ${p.error}` : k) });
  const g = {
    sel: rect(1, 1) as CellRect,
    sels: null as CellRect[] | null,
    active: { row: 1, col: 1 },
    editable: true,
    readOnly: false,
    editing: false,
    sheet: "KQKD" as string | undefined,
    file: "BCTC.xlsx",
    notesOn: true,
  };
  const notices: Array<[string, Record<string, string | number> | undefined, boolean | undefined]> = [];
  const opened: string[] = [];
  const jumps: Array<[string | null, number, number]> = [];
  const actions: Array<[string, unknown]> = [];
  const a = createCellActions({
    transport,
    writer: history,
    sheetName: () => g.sheet,
    selection: () => g.sel,
    selections: () => g.sels ?? [g.sel],
    active: () => g.active,
    notesOn: () => g.notesOn,
    editable: () => g.editable,
    readOnly: () => g.readOnly,
    editing: () => g.editing,
    saving: () => history.state().saving,
    refusal: (e) => binaryEditOff(g.file, e),
    jump: (sheet, row, col) => void jumps.push([sheet, row, col]),
    openUrl: (url) => void opened.push(url),
    notify: (k, p, warn) => notices.push([k, p, warn]),
    onAction: (id, t) => actions.push([id, t]),
    ...over,
  });
  const states: unknown[] = [];
  a.onChange((s) => states.push(s));
  return { a, history, calls, f, g, notices, historyNotices, opened, jumps, actions, states };
}

describe("cell links (pure)", () => {
  it("follows a web address to the host and a place to a jump; an unreadable place goes nowhere", () => {
    expect(linkTarget({ url: "https://example.com", location: "S!A1" })).toEqual({ kind: "url", url: "https://example.com" });
    expect(linkTarget({ url: null, location: "'My sheet'!$C$4" })).toEqual({ kind: "place", sheet: "My sheet", row: 3, col: 2 });
    expect(linkTarget({ url: null, location: "B2" })).toEqual({ kind: "place", sheet: null, row: 1, col: 1 });
    expect(linkTarget({ url: null, location: "nowhere" })).toBeNull();
    expect(linkTarget({ url: null, location: null })).toBeNull();
  });

  it("finds a note on its cell and a link anywhere in its range", () => {
    const notes = { comments: [note(1, 1)], links: [link(3, 0, { lastRow: 4, lastCol: 2 })] };
    expect(commentAt(notes, 1, 1)?.text).toBe("check this");
    expect(commentAt(notes, 1, 2)).toBeNull();
    expect(commentAt(null, 1, 1)).toBeNull();
    expect(linkAt(notes, 4, 2)).toBe(notes.links[0]);
    expect(linkAt(notes, 5, 2)).toBeNull();
  });

  it("quotes a thread one line per comment", () => {
    const c = note(0, 0, { author: "", text: "a", replies: [{ author: "Minh", text: "b", at: null, byAgent: true }] });
    expect(threadText(c)).toBe("?: a\nMinh: b");
  });

  it("binary formats refuse a note and a link on .xls only", () => {
    expect(binaryEditOff("d/BCTC.xls", "note")).toEqual({ key: "binary_off_note", params: { ext: ".xls" } });
    expect(binaryEditOff("BCTC.XLS", "link")).toEqual({ key: "binary_off_link", params: { ext: ".xls" } });
    expect(binaryEditOff("BCTC.xlsb", "note")).toBeNull();
    expect(binaryEditOff("BCTC.xlsb", "hide")).toEqual({ key: "binary_off_hide", params: { ext: ".xlsb" } });
    expect(binaryEditOff("BCTC.xlsx", "link")).toBeNull();
  });

  it("⌘K / Ctrl+K is the link key; Delete clears only a multi-cell selection", () => {
    expect(cellActionKey(key("k", { metaKey: true }), rect(1, 1))).toBe("link");
    expect(cellActionKey(key("K", { ctrlKey: true }), rect(1, 1))).toBe("link");
    expect(cellActionKey(key("k", { metaKey: true, shiftKey: true }), rect(1, 1))).toBeNull();
    expect(cellActionKey(key("k", { metaKey: true, altKey: true }), rect(1, 1))).toBeNull();
    expect(cellActionKey(key("Delete"), rect(1, 1, 2, 1))).toBe("clear");
    expect(cellActionKey(key("Delete"), rect(1, 1))).toBeNull();
    expect(cellActionKey(key("Delete", { metaKey: true }), rect(1, 1, 2, 2))).toBeNull();
    expect(cellActionKey(key("Delete", { altKey: true }), rect(1, 1, 2, 2))).toBeNull();
    expect(cellActionKey(key("Backspace"), rect(1, 1, 2, 2))).toBeNull();
  });
});

describe("corners and popover (pure)", () => {
  const view: ViewState = { scrollLeft: 0, scrollTop: 0, width: 400, height: 300 };
  const geo: NoteGeometry = {
    boxes: (r: CellRect): Box[] => (r.firstRow > 50 ? [] : [{ left: r.firstCol * 10, top: r.firstRow * 10, width: (r.lastCol - r.firstCol + 1) * 10, height: (r.lastRow - r.firstRow + 1) * 10 }]),
    mergeAt: (row, col) => (row === 1 && col === 1 ? rect(1, 1, 2, 2) : null),
  };

  it("a corner for every note on screen: agent-written ones marked, resolved ones muted", () => {
    const notes = {
      comments: [note(1, 1), note(3, 0, { done: true }), note(4, 4, { replies: [{ author: "x", text: "y", at: null, byAgent: true }] }), note(60, 0)],
      links: [],
    };
    expect(noteCorners(geo, view, notes)).toEqual([
      { left: 10, top: 10, width: 10, height: 10, key: "1:1", agent: false, done: false },
      { left: 0, top: 30, width: 10, height: 10, key: "3:0", agent: false, done: true },
      { left: 40, top: 40, width: 10, height: 10, key: "4:4", agent: true, done: false },
    ]);
    expect(noteCorners(null, view, notes)).toEqual([]);
    expect(noteCorners(geo, view, null)).toEqual([]);
  });

  it("the popover shows the hovered note, else the active cell's, over its merge; none while a box or editor is open", () => {
    const notes = { comments: [note(1, 1), note(5, 5)], links: [] };
    const base = { notes, dialog: null, hover: null };
    expect(notePopover(geo, view, base, false, { row: 1, col: 1 })).toEqual({ box: { left: 10, top: 10, width: 20, height: 20 }, comment: notes.comments[0], hovered: false });
    expect(notePopover(geo, view, { ...base, hover: { row: 5, col: 5 } }, false, { row: 1, col: 1 })).toMatchObject({ comment: notes.comments[1], hovered: true });
    expect(notePopover(geo, view, { ...base, hover: { row: 0, col: 0 } }, false, { row: 1, col: 1 })).toBeNull();
    expect(notePopover(geo, view, base, true, { row: 1, col: 1 })).toBeNull();
    expect(notePopover(geo, view, { ...base, dialog: { kind: "link", row: 0, col: 0, address: "", exists: false } }, false, { row: 1, col: 1 })).toBeNull();
    expect(notePopover(null, view, base, false, { row: 1, col: 1 })).toBeNull();
  });
});

describe("createCellActions", () => {
  it("reads the sheet's notes and links; a failed read or notes off leave none; a late answer is dropped", async () => {
    const { a, calls, f, g } = setup();
    expect(a.state().notes).toBeNull();
    await a.refresh();
    expect(calls.reads).toEqual(["KQKD"]);
    expect(a.commentAt(1, 1)?.text).toBe("check this");
    expect(a.linkAt(3, 2)?.location).toBe("Other!B5");

    f.readFails = true;
    await a.refresh();
    expect(a.state().notes).toBeNull();
    f.readFails = false;

    // A read for the old sheet that answers after the new one is dropped.
    const old = a.refresh();
    g.sheet = "Other";
    const fresh = { comments: [], links: [] };
    const notes = f.notes;
    f.notes = fresh;
    const now = a.refresh();
    await Promise.all([old, now]);
    expect(a.state().notes).toBe(fresh);
    f.notes = notes;

    g.notesOn = false;
    await a.refresh();
    expect(a.state().notes).toBeNull();
    expect(calls.reads).toHaveLength(4);
    g.notesOn = true;
    g.sheet = undefined;
    await a.refresh();
    expect(calls.reads).toHaveLength(4);

    // Going away: a read in flight does not land.
    g.sheet = "KQKD";
    const late = a.refresh();
    a.dispose();
    await late;
    expect(a.state().notes).toBeNull();
  });

  it("clear contents empties every selected range in one write; undo reverts the snapshot, redo clears again", async () => {
    const { a, history, calls, g, notices } = setup();
    g.sels = [rect(1, 1, 2, 2), rect(5, 0)];
    expect(await a.clearContents()).toBe(true);
    expect(calls.clears).toEqual([["KQKD", [rect(1, 1, 2, 2), rect(5, 0)], "v1"]]);
    expect(notices).toEqual([["canvas_contents_cleared", undefined, undefined]]);
    expect(history.state().undoStack).toHaveLength(1);
    await history.undo();
    expect(calls.reverts).toEqual([["rev1", "v2"]]);
    await history.redo();
    expect(calls.clears[1]).toEqual(["KQKD", [rect(1, 1, 2, 2), rect(5, 0)], "v3"]);
    // Redo's write has its own revision.
    await history.undo();
    expect(calls.reverts[1]).toEqual(["rev3", "v4"]);
  });

  it("clear contents uses the selection when the host has no ranges; extra fields of a range are not sent", async () => {
    const { a, calls, g } = setup({ selections: undefined });
    g.sel = { ...rect(0, 0, 3, 1), extra: 1 } as CellRect;
    await a.clearContents();
    expect(calls.clears[0][1]).toEqual([rect(0, 0, 3, 1)]);
  });

  it("the note box: opens on the active cell with its note; saves; empty text deletes it; undo reverts", async () => {
    const { a, history, calls, g, notices, states } = setup();
    await a.refresh();
    a.openComment();
    expect(a.state().dialog).toEqual({ kind: "comment", row: 1, col: 1, text: "check this", exists: true, note: a.commentAt(1, 1) });
    expect(await a.saveComment("fixed")).toBe(true);
    expect(calls.edits[0]).toEqual(["KQKD", 1, 1, { kind: "setComment", text: "fixed" }, "v1"]);
    expect(a.state().dialog).toBeNull();
    expect(notices.at(-1)?.[0]).toBe("canvas_note_saved");

    a.openComment();
    expect(await a.saveComment("   ")).toBe(true);
    expect(calls.edits[1][3]).toEqual({ kind: "deleteComment" });
    expect(notices.at(-1)?.[0]).toBe("canvas_note_deleted");
    expect(history.state().undoStack).toHaveLength(2);
    await history.undo();
    expect(calls.reverts).toEqual([["rev2", "v3"]]);

    // A new note on an empty cell: empty text just closes the box.
    g.active = { row: 7, col: 3 };
    a.openComment();
    expect(a.state().dialog).toMatchObject({ kind: "comment", row: 7, col: 3, text: "", exists: false, note: null });
    expect(await a.saveComment("")).toBe(false);
    expect(a.state().dialog).toBeNull();
    expect(calls.edits).toHaveLength(2);
    expect(states.length).toBeGreaterThan(0);
  });

  it("the thread: a reply, resolve and reopen are one write each on the box's cell; none on a new note", async () => {
    const { a, history, calls, g, notices } = setup();
    await a.refresh();
    a.openComment();
    g.active = { row: 9, col: 9 }; // the box keeps its own cell
    expect(await a.sendReply("  ")).toBe(false);
    expect(await a.sendReply("done in v2")).toBe(true);
    expect(calls.edits[0]).toEqual(["KQKD", 1, 1, { kind: "reply", text: "done in v2" }, "v1"]);
    expect(notices.at(-1)?.[0]).toBe("canvas_note_replied");
    expect(a.state().dialog).toBeNull();

    g.active = { row: 1, col: 1 };
    a.openComment();
    expect(await a.setResolved(true)).toBe(true);
    expect(calls.edits[1][3]).toEqual({ kind: "resolve", done: true });
    expect(notices.at(-1)?.[0]).toBe("canvas_note_resolved");
    a.openComment();
    expect(await a.setResolved(false)).toBe(true);
    expect(calls.edits[2][3]).toEqual({ kind: "resolve", done: false });
    expect(notices.at(-1)?.[0]).toBe("canvas_note_reopened");
    expect(history.state().undoStack).toHaveLength(3);

    g.active = { row: 7, col: 3 };
    a.openComment();
    expect(await a.sendReply("x")).toBe(false);
    expect(await a.setResolved(true)).toBe(false);
    expect(await a.deleteComment()).toBe(false);
    expect(calls.edits).toHaveLength(3);
    // Without a box nothing is written.
    a.close();
    expect(await a.saveComment("x")).toBe(false);
    expect(await a.saveLink("https://example.com")).toBe(false);
    expect(await a.removeLink()).toBe(false);
  });

  it("the link box: a web address, a bare host, a place; an invalid address keeps the box; remove", async () => {
    const { a, calls, g, notices } = setup();
    await a.refresh();
    g.active = { row: 2, col: 2 };
    a.openLinkBox();
    expect(a.state().dialog).toEqual({ kind: "link", row: 2, col: 2, address: "https://example.com", exists: true });
    expect(await a.saveLink("hello world")).toBe(false);
    expect(notices.at(-1)).toEqual(["canvas_link_invalid", undefined, true]);
    expect(a.state().dialog).not.toBeNull();
    expect(await a.saveLink("example.org/docs")).toBe(true);
    expect(calls.edits[0]).toEqual(["KQKD", 2, 2, { kind: "setLink", url: "https://example.org/docs" }, "v1"]);
    expect(notices.at(-1)?.[0]).toBe("canvas_link_saved");

    g.active = { row: 3, col: 1 }; // inside the place link's range
    a.openLinkBox();
    expect(a.state().dialog).toMatchObject({ address: "Other!B5", exists: true });
    expect(await a.saveLink("c9")).toBe(true);
    expect(calls.edits[1][3]).toEqual({ kind: "setLink", location: "KQKD!C9" });
    a.openLinkBox();
    expect(await a.removeLink()).toBe(true);
    expect(calls.edits[2][3]).toEqual({ kind: "removeLink" });
    expect(notices.at(-1)?.[0]).toBe("canvas_link_removed");

    g.active = { row: 8, col: 8 };
    a.openLinkBox();
    expect(a.state().dialog).toMatchObject({ address: "", exists: false });
    expect(await a.removeLink()).toBe(false);
  });

  it("⌘-click follows a link: web addresses go to the host, places jump; a failure is a notice", async () => {
    const opened: string[] = [];
    const { a, f, jumps, notices } = setup({
      openUrl: (url) => {
        if (url.includes("broken")) throw new Error("no browser");
        opened.push(url);
      },
    });
    await a.refresh();
    expect(a.click({ metaKey: false, ctrlKey: false }, { row: 2, col: 2 })).toBe(false);
    expect(a.click({ metaKey: true, ctrlKey: false }, null)).toBe(false);
    expect(a.click({ metaKey: true, ctrlKey: false }, { row: 9, col: 9 })).toBe(false);
    expect(a.click({ metaKey: true, ctrlKey: false }, { row: 2, col: 2 })).toBe(true);
    expect(a.click({ metaKey: false, ctrlKey: true }, { row: 3, col: 2 })).toBe(true);
    await tick();
    expect(opened).toEqual(["https://example.com"]);
    expect(jumps).toEqual([["Other", 4, 1]]);

    f.notes = { comments: [], links: [link(0, 0, { url: "https://broken.example" }), link(1, 0, { location: "nowhere" })] };
    await a.refresh();
    await a.follow(a.linkAt(0, 0)!);
    await a.follow(a.linkAt(1, 0)!);
    expect(notices.map((n) => n[0])).toEqual(["canvas_link_open_failed", "canvas_link_open_failed"]);
    expect(notices.every((n) => n[2] === true)).toBe(true);
  });

  it("hover keeps the cell under the pointer and announces only a change", async () => {
    const { a, states } = setup();
    const n = states.length;
    a.setHover({ row: 1, col: 1 });
    a.setHover({ row: 1, col: 1 });
    expect(states.length).toBe(n + 1);
    expect(a.state().hover).toEqual({ row: 1, col: 1 });
    a.setHover(null);
    a.setHover(null);
    expect(states.length).toBe(n + 2);
    expect(a.state().hover).toBeNull();
  });

  it("menu entries: labels follow the active cell's note and link; read-only disables them; none when not editable", async () => {
    const { a, g } = setup();
    await a.refresh();
    const strip = (es: ReturnType<typeof a.menu>) => es.map(({ run: _run, ...e }) => e);
    expect(strip(a.menu())).toEqual([
      { id: "clear-contents", labelKey: "canvas_menu_clear_contents", icon: "mdi:eraser", disabled: false, off: null },
      { id: "comment", labelKey: "canvas_menu_comment_edit", icon: "mdi:comment-edit-outline", disabled: false, off: null },
      { id: "link", labelKey: "canvas_menu_link", icon: "mdi:link-variant", disabled: false, off: null },
    ]);
    g.active = { row: 2, col: 2 };
    expect(strip(a.menu()).map((e) => [e.labelKey, e.icon])).toEqual([
      ["canvas_menu_clear_contents", "mdi:eraser"],
      ["canvas_menu_comment", "mdi:comment-plus-outline"],
      ["canvas_menu_link_edit", "mdi:link-variant"],
    ]);
    a.menu()[2].run();
    expect(a.state().dialog).toMatchObject({ kind: "link", exists: true });
    a.close();
    a.menu()[1].run();
    expect(a.state().dialog).toMatchObject({ kind: "comment", exists: false });
    a.close();
    g.readOnly = true;
    expect(a.menu().map((e) => e.disabled)).toEqual([true, true, true]);
    g.editable = false;
    expect(a.menu()).toEqual([]);
  });

  it("an .xls greys out a new note and a link with the reason, and refuses to open them; clear contents stays", async () => {
    const { a, g, notices } = setup();
    g.file = "desk/BCTC.xls";
    const m = a.menu();
    expect(m.map((e) => [e.id, e.disabled, e.off?.key ?? null])).toEqual([
      ["clear-contents", false, null],
      ["comment", true, "binary_off_note"],
      ["link", true, "binary_off_link"],
    ]);
    expect(m[1].off?.params).toEqual({ ext: ".xls" });
    expect(a.handleKey(key("k", { metaKey: true }))).toBe(true);
    expect(notices).toEqual([["binary_off_link", { ext: ".xls" }, true]]);
    a.openComment();
    expect(notices.at(-1)).toEqual(["binary_off_note", { ext: ".xls" }, true]);
    expect(a.state().dialog).toBeNull();
    // An .xlsb keeps notes and links on.
    g.file = "desk/BCTC.xlsb";
    expect(a.menu().map((e) => e.off)).toEqual([null, null, null]);
  });

  it("keys: ⌘K opens the link box, Delete on several cells clears them; not while editing, in a box or not editable", async () => {
    const { a, calls, g } = setup();
    expect(a.handleKey(key("k", { metaKey: true }))).toBe(true);
    expect(a.state().dialog?.kind).toBe("link");
    // A box is open: keys are the box's.
    expect(a.handleKey(key("k", { metaKey: true }))).toBe(false);
    a.close();
    expect(a.handleKey(key("Delete"))).toBe(false); // one cell: the editor's Delete
    g.sel = rect(1, 1, 3, 2);
    expect(a.handleKey(key("Delete"))).toBe(true);
    await tick();
    expect(calls.clears).toHaveLength(1);
    g.editing = true;
    expect(a.handleKey(key("Delete"))).toBe(false);
    g.editing = false;
    g.editable = false;
    expect(a.handleKey(key("k", { ctrlKey: true }))).toBe(false);
    g.editable = true;
    expect(a.handleKey(key("x", { metaKey: true }))).toBe(false);
  });

  it("read-only: the busy notice and no write; boxes do not open; an open editor or a write in flight writes nothing", async () => {
    const { a, calls, g, notices } = setup();
    await a.refresh();
    g.readOnly = true;
    expect(await a.clearContents()).toBe(false);
    expect(notices).toEqual([["canvas_edit_busy_notice", undefined, true]]);
    a.openComment();
    a.openLinkBox();
    expect(a.state().dialog).toBeNull();
    expect(a.canEdit()).toBe(false);
    g.readOnly = false;
    g.editing = true;
    expect(await a.clearContents()).toBe(false);
    expect(notices).toHaveLength(1); // not read-only: no notice
    g.editing = false;
    const first = a.clearContents();
    expect(await a.clearContents()).toBe(false);
    expect(await first).toBe(true);
    g.sheet = undefined;
    expect(await a.clearContents()).toBe(false);
    expect(calls.clears).toHaveLength(1);
  });

  it("a refused write keeps the box open and records no step; a write without a revision keeps no step", async () => {
    const { a, history, f, notices, historyNotices } = setup();
    await a.refresh();
    a.openComment();
    f.refuse = { kind: "invalid", message: "resolve_unsupported: not in this format" };
    expect(await a.setResolved(true)).toBe(false);
    expect(historyNotices.at(-1)).toContain("resolve_unsupported");
    expect(a.state().dialog).not.toBeNull();
    expect(notices).toEqual([]);
    f.revision = false;
    expect(await a.saveComment("x")).toBe(true);
    expect(history.state().undoStack).toHaveLength(0);
  });

  it("host actions go through onAction with the note's cell and sheet", () => {
    const { a, actions } = setup();
    const c = note(4, 2);
    a.action("ask", c);
    a.action("history", c);
    expect(actions).toEqual([
      ["ask", { sheet: "KQKD", row: 4, col: 2, comment: c }],
      ["history", { sheet: "KQKD", row: 4, col: 2, comment: c }],
    ]);
  });
});
