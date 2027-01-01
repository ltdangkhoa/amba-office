// List validation, headless, over a fake transport: the active cell's rule, the list's keys,
// picking, the check of typed values against `errorStyle`, the cache and the pure rules.
import { NUMBERS_VI_VN, type OfficeLocale } from "./numberLocale.js";
import { describe, expect, it, vi } from "vitest";
import { IDLE_WAIT_MS } from "./editHistory.js";
import { newDataRule, type CellRule, type DataRule } from "./dataValidation.js";
import type { ListValidationTransport, SpreadsheetValidationList } from "./editTransport.js";
import {
  createListValidation,
  editorPickWrite,
  listIndexOf,
  listVerdict,
  settleTruncated,
  VALIDATION_CACHE_LIMIT,
  type ListConfirm,
  type ListConfirmAnswer,
  type ListValidationKey,
  type ListValidationOptions,
} from "./listValidation.js";

const rule = (over: Partial<SpreadsheetValidationList> = {}): SpreadsheetValidationList => ({
  items: ["Red", "Green", "Yellow"],
  truncated: false,
  allowBlank: true,
  showErrorMessage: true,
  errorStyle: "stop",
  errorTitle: null,
  error: null,
  ...over,
});

const flush = () => new Promise((r) => setTimeout(r, 0));

/** Options of a list on S!B3 (0-based 2, 1) of version v1, editable, in English. */
const baseOptions = (): Omit<ListValidationOptions, "transport"> => ({
  sheetName: () => "S",
  fileVersion: () => "v1",
  active: () => ({ row: 2, col: 1 }),
  editable: () => true,
  currentText: () => "",
  write: () => true,
  notify: () => {},
  defaultMessage: () => "default",
  locale: () => "en",
});

function setup(found: SpreadsheetValidationList | null | (() => Promise<SpreadsheetValidationList | null>) = rule(), over: Partial<ListValidationOptions> = {}) {
  const reads: Array<[string, number, number, OfficeLocale | undefined]> = [];
  const written: string[] = [];
  const moves: Array<string | null | undefined> = [];
  const notes: Array<[string, string]> = [];
  const f = { active: { row: 2, col: 1 }, version: "v1" as string | undefined, sheet: "S" as string | undefined, editable: true, text: "Green" };
  const transport: ListValidationTransport = {
    readValidationList(sheet, row, col, locale) {
      reads.push([sheet, row, col, locale]);
      return typeof found === "function" ? found() : Promise.resolve(found);
    },
  };
  const v = createListValidation({
    transport,
    sheetName: () => f.sheet,
    fileVersion: () => f.version,
    active: () => f.active,
    editable: () => f.editable,
    currentText: () => f.text,
    write: (value, move) => (written.push(value), moves.push(move), true),
    notify: (text, tone) => notes.push([text, tone]),
    defaultMessage: () => "default",
    locale: () => "en",
    ...over,
  });
  const changes: number[] = [];
  v.onChange((s) => changes.push(s.index));
  const key = (k: string, mods: Partial<ListValidationKey> = {}) => v.handleKey({ key: k, altKey: false, ctrlKey: false, metaKey: false, ...mods });
  return { v, reads, written, moves, notes, f, key, changes };
}

describe("list validation rules", () => {
  it("opens on the cell's shown text or its underlying value, else the first item", () => {
    expect(listIndexOf(rule(), "Yellow")).toBe(2);
    expect(listIndexOf({ items: ["01/05/2026", "1,200.50"], values: ["46027", "1200.5"] }, "1200.5")).toBe(1);
    expect(listIndexOf(rule(), "Blue")).toBe(0);
  });

  it("a verdict per error style; empty, formulas, listed (any case), shown or underlying values and truncated lists pass", () => {
    expect(listVerdict(rule(), "Blue")).toEqual({ kind: "refuse", message: null });
    expect(listVerdict(rule({ error: "Pick one" }), "Blue")).toEqual({ kind: "refuse", message: "Pick one" });
    expect(listVerdict(rule({ errorStyle: "warning" }), "Blue")).toEqual({ kind: "note", message: null, warn: true });
    expect(listVerdict(rule({ errorStyle: "information" }), "Blue")).toEqual({ kind: "note", message: null, warn: false });
    for (const ok of ["", "  ", "=A1", "green", " Red ", "GREEN"]) expect(listVerdict(rule(), ok)).toEqual({ kind: "ok" });
    // "Ignore blank" off: an empty value is outside the list, per error style; formulas still pass.
    expect(listVerdict(rule({ allowBlank: false, error: "Required" }), "")).toEqual({ kind: "refuse", message: "Required" });
    expect(listVerdict(rule({ allowBlank: false }), "   ")).toEqual({ kind: "refuse", message: null });
    expect(listVerdict(rule({ allowBlank: false, errorStyle: "warning" }), "")).toEqual({ kind: "note", message: null, warn: true });
    expect(listVerdict(rule({ allowBlank: false, showErrorMessage: false }), "")).toEqual({ kind: "ok" });
    expect(listVerdict(rule({ allowBlank: false, truncated: true }), "")).toEqual({ kind: "refuse", message: null });
    expect(listVerdict(rule({ allowBlank: false }), "=A1")).toEqual({ kind: "ok" });
    expect(listVerdict(rule({ values: ["46027"] }), "46027")).toEqual({ kind: "ok" });
    expect(listVerdict(rule({ truncated: true }), "Blue")).toEqual({ kind: "ok" });
    expect(listVerdict(rule({ showErrorMessage: false }), "Blue")).toEqual({ kind: "ok" });
    expect(listVerdict(null, "Blue")).toEqual({ kind: "ok" });
  });

  it("editorPickWrite types the value through the editor, or says it is busy", async () => {
    const log: string[] = [];
    let opens = true;
    const write = editorPickWrite({ open: (v) => (log.push(`open ${v}`), opens), commit: async (m) => log.push(`commit ${m}`) }, (k) => log.push(k));
    expect(await write("Red")).toBe(true);
    expect(await write("Blue", "right")).toBe(true);
    opens = false;
    expect(await write("Green", "left")).toBe(false);
    expect(log).toEqual(["open Red", "commit null", "open Blue", "commit right", "open Green", "canvas_edit_busy_notice"]);
  });
});

describe("settleTruncated", () => {
  it("asks only for a truncated list's missing value, and keeps the mark when the host cannot say", async () => {
    const calls: string[] = [];
    const ask = (answer: boolean | null | Error) => (value: string) => {
      calls.push(value);
      return answer instanceof Error ? Promise.reject(answer) : Promise.resolve(answer);
    };
    const r = rule({ truncated: true });
    expect(await settleTruncated(r, "Blue", ask(true))).toBeNull();
    expect(await settleTruncated(r, "Blue", ask(false))).toEqual({ ...r, truncated: false });
    expect(await settleTruncated(r, "Blue", ask(null))).toBe(r);
    expect(await settleTruncated(r, "Blue", ask(new Error("no host")))).toBe(r);
    expect(await settleTruncated(r, "Blue", undefined)).toBe(r);
    expect(calls).toEqual(["Blue", "Blue", "Blue", "Blue"]);
    // Listed, blank, a formula, no error message, or a whole list: nothing to ask.
    for (const [rr, value] of [[r, "red"], [r, ""], [r, "=A1"], [rule({ truncated: true, showErrorMessage: false }), "Blue"], [rule(), "Blue"]] as const) {
      expect(await settleTruncated(rr, value, ask(false))).toBe(rr);
    }
    expect(await settleTruncated(null, "Blue", ask(false))).toBeNull();
    expect(calls).toHaveLength(4);
    expect(listVerdict(await settleTruncated(r, "Blue", ask(false)), "Blue")).toEqual({ kind: "refuse", message: null });
  });
});

describe("createListValidation", () => {
  it("reads the selected cell's rule (0-based) and offers the list", async () => {
    const { v, reads } = setup();
    await v.refresh();
    expect(reads).toEqual([["S", 2, 1, "en"]]);
    expect(v.hasList()).toBe(true);
    expect(v.state().rule?.items).toEqual(["Red", "Green", "Yellow"]);
  });

  it("shows formatted source values and writes the underlying one on pick", async () => {
    const { v, written, key, f } = setup(rule({ items: ["01/05/2026", "1,200.50"], values: ["46027", "1200.5"] }));
    f.text = "";
    await v.refresh();
    key("ArrowDown", { altKey: true });
    key("ArrowDown");
    expect(v.state().index).toBe(1);
    key("Enter");
    await flush();
    expect(written).toEqual(["1200.5"]);
    // Typing either the shown text or the underlying value is inside the list.
    expect(await v.allows("S", 2, 1, "46027")).toBe(true);
    expect(await v.allows("S", 2, 1, "01/05/2026")).toBe(true);
  });

  it("offers nothing for a cell without a rule or with an empty list", async () => {
    const a = setup(null);
    await a.v.refresh();
    expect(a.v.hasList()).toBe(false);
    expect(a.key("ArrowDown", { altKey: true })).toBe(false);
    const b = setup(rule({ items: [] }));
    await b.v.refresh();
    expect(b.v.hasList()).toBe(false);
    expect(b.v.show()).toBe(false);
  });

  it("a rule with its arrow hidden offers no list but still checks typed values (Excel)", async () => {
    const { v, key, notes } = setup(rule({ arrowHidden: true, error: "Pick from the list" }));
    await v.refresh();
    // The rule is read (the host knows the cell is validated), but there is no ▾ and no list.
    expect(v.state().rule?.arrowHidden).toBe(true);
    expect(v.hasList()).toBe(false);
    expect(v.show()).toBe(false);
    // Alt+↓ is still the list's key: handled (the host does not move the selection), nothing opens.
    expect(key("ArrowDown", { altKey: true })).toBe(true);
    expect(v.state().open).toBe(false);
    expect(key("ArrowDown")).toBe(false);
    // A cell without a rule leaves Alt+↓ to the host.
    const none = setup(null);
    await none.v.refresh();
    expect(none.key("ArrowDown", { altKey: true })).toBe(false);
    v.toggle();
    expect(v.state().open).toBe(false);
    // Typed values are checked as for any list rule.
    expect(await v.allows("S", 2, 1, "yellow")).toBe(true);
    expect(await v.allows("S", 2, 1, "Purple")).toBe(false);
    expect(notes).toEqual([["Pick from the list", "warn"]]);
    // `arrowHidden: false` is the plain list.
    const shown = setup(rule({ arrowHidden: false }));
    await shown.v.refresh();
    expect(shown.v.hasList()).toBe(true);
  });

  it("Alt+↓ opens on the value in place; arrows move, Enter picks, Esc closes", async () => {
    const { v, written, key } = setup();
    await v.refresh();
    expect(key("ArrowDown")).toBe(false);
    expect(key("ArrowDown", { altKey: true, ctrlKey: true })).toBe(false);
    expect(key("ArrowDown", { altKey: true })).toBe(true);
    expect(v.state().open).toBe(true);
    expect(v.state().index).toBe(1);
    key("ArrowDown");
    key("ArrowDown");
    expect(v.state().index).toBe(2);
    key("ArrowUp");
    expect(v.state().index).toBe(1);
    key("Home");
    expect(v.state().index).toBe(0);
    expect(key("Enter")).toBe(true);
    await flush();
    expect(written).toEqual(["Red"]);
    expect(v.state().open).toBe(false);
    key("ArrowDown", { altKey: true });
    expect(key("Escape")).toBe(true);
    expect(v.state().open).toBe(false);
    expect(written).toHaveLength(1);
  });

  it("End, PageUp and PageDown stay inside the list; Tab picks the highlighted item and moves right (Excel)", async () => {
    const items = Array.from({ length: 20 }, (_, i) => `v${i}`);
    const { v, key, f, written, moves } = setup(rule({ items }));
    f.text = "v3";
    await v.refresh();
    key("ArrowDown", { altKey: true });
    expect(v.state().index).toBe(3);
    key("PageDown");
    expect(v.state().index).toBe(11);
    key("PageDown");
    key("PageDown");
    expect(v.state().index).toBe(19);
    key("PageUp");
    expect(v.state().index).toBe(11);
    key("End");
    expect(v.state().index).toBe(19);
    expect(key("Tab")).toBe(true);
    expect(v.state().open).toBe(false);
    await flush();
    expect(written).toEqual(["v19"]);
    expect(moves).toEqual(["right"]);
  });

  it("Shift+Tab picks and moves left; Enter and a click pick without a move; Tab on a closed list is the grid's", async () => {
    const { v, written, moves, key } = setup();
    await v.refresh();
    expect(key("Tab")).toBe(false);
    key("ArrowDown", { altKey: true });
    key("ArrowDown");
    expect(key("Tab", { shiftKey: true })).toBe(true);
    await flush();
    key("ArrowDown", { altKey: true });
    key("Enter");
    await flush();
    await v.pick(0);
    expect(written).toEqual(["Yellow", "Green", "Red"]);
    expect(moves).toEqual(["left", null, null]);
  });

  it("typing closes the list and goes on to the grid; other keys leave it open", async () => {
    const { v, key } = setup();
    await v.refresh();
    key("ArrowDown", { altKey: true });
    expect(key("Shift")).toBe(false);
    expect(v.state().open).toBe(true);
    expect(key("a")).toBe(false);
    expect(v.state().open).toBe(false);
    for (const k of ["Delete", "Backspace", "F2"]) {
      key("ArrowDown", { altKey: true });
      expect(key(k)).toBe(false);
      expect(v.state().open).toBe(false);
    }
  });

  it("the button toggles; a hover highlights; a pick past the list writes nothing", async () => {
    const { v, written } = setup();
    await v.refresh();
    v.toggle();
    expect(v.state().open).toBe(true);
    v.setIndex(2);
    expect(v.state().index).toBe(2);
    v.toggle();
    expect(v.state().open).toBe(false);
    await v.pick(7);
    expect(written).toEqual([]);
  });

  it("closes and drops the rule when the selection moves; a late answer is dropped", async () => {
    let answer!: (r: SpreadsheetValidationList | null) => void;
    let slow = false;
    const { v, f } = setup(() => (slow ? new Promise((r) => (answer = r)) : Promise.resolve(rule())));
    await v.refresh();
    v.show();
    slow = true;
    f.active = { row: 3, col: 1 };
    const first = v.refresh();
    expect(v.state().open).toBe(false);
    expect(v.state().rule).toBeNull();
    await flush();
    const late = answer;
    f.active = { row: 4, col: 1 };
    const second = v.refresh();
    await flush();
    late(rule({ items: ["late"] }));
    answer(rule({ items: ["now"] }));
    await Promise.all([first, second]);
    expect(v.state().rule?.items).toEqual(["now"]);
  });

  /** Reads that are answered by the spec, one after the other. */
  function slowly(over: Partial<ListValidationOptions> = {}) {
    const answers: Array<(r: SpreadsheetValidationList | null) => void> = [];
    const passed: string[] = [];
    const t = setup(() => new Promise((r) => answers.push(r)), { noList: (e) => passed.push(e.key), ...over });
    const answer = async (r: SpreadsheetValidationList | null) => {
      await flush();
      answers.shift()!(r);
      await flush();
    };
    return { ...t, answer, passed, down: () => t.key("ArrowDown", { altKey: true }) };
  }

  it("Alt+↓ while the rule is read waits for it: the list opens, nothing happens with its arrow hidden, and without a rule the host is told", async () => {
    for (const [found, open, told] of [[rule(), true, 0], [rule({ arrowHidden: true }), false, 0], [null, false, 1]] as const) {
      const t = slowly();
      void t.v.refresh();
      expect(t.down()).toBe(true);
      t.key("Alt");
      expect(t.v.state().open).toBe(false);
      await t.answer(found);
      expect([t.v.state().open, t.passed.length]).toEqual([open, told]);
    }
  });

  it("Alt+↓ is forgotten by another key and on another cell", async () => {
    const a = slowly();
    void a.v.refresh();
    a.down();
    expect(a.key("ArrowRight")).toBe(false);
    await a.answer(rule());
    expect(a.v.state().open).toBe(false);
    const b = slowly();
    void b.v.refresh();
    b.down();
    b.f.active = { row: 5, col: 1 };
    void b.v.refresh();
    await b.answer(rule());
    await b.answer(rule());
    expect([b.v.state().open, b.passed]).toEqual([false, []]);
  });

  it("Alt+↓ is about the cell selected now, also before the host said that the selection moved", async () => {
    const t = slowly();
    void t.v.refresh();
    await t.answer(rule({ items: ["old"] }));
    t.f.active = { row: 3, col: 1 };
    expect(t.down()).toBe(true);
    expect(t.v.state().open).toBe(false);
    void t.v.refresh();
    await t.answer(rule({ items: ["new"] }));
    expect([t.v.state().open, t.v.state().rule?.items]).toEqual([true, ["new"]]);
  });

  it("a new version of the file keeps the open list and its marked item; the list goes when the rule has gone", async () => {
    const t = slowly();
    void t.v.refresh();
    await t.answer(rule());
    t.v.show();
    t.v.setIndex(2);
    t.f.version = "v2";
    void t.v.refresh();
    expect([t.v.state().open, t.v.state().index]).toEqual([true, 2]);
    await t.answer(rule({ items: ["Yellow", "Red"] }));
    expect([t.v.state().open, t.v.state().index]).toEqual([true, 0]);
    t.f.version = "v3";
    void t.v.refresh();
    await t.answer(null);
    expect([t.v.state().open, t.v.state().rule]).toEqual([false, null]);
  });

  it("the marked item is gone in the new version: the list closes instead of marking another one", async () => {
    const t = slowly();
    void t.v.refresh();
    await t.answer(rule());
    t.v.show();
    t.v.setIndex(1);
    t.f.version = "v2";
    void t.v.refresh();
    await t.answer(rule({ items: ["Red", "Blue", "Yellow"] }));
    expect(t.v.state().open).toBe(false);
  });

  it("closes when someone else changed the file or cells were moved, also before the host said so; nothing is written", async () => {
    for (const change of ["outside", "moved"] as const) {
      const n = { outside: 0, moved: 0 };
      const t = slowly({ fileMark: () => String(n.outside), cellsMoved: () => n.moved });
      void t.v.refresh();
      await t.answer(rule());
      t.v.show();
      n[change]++;
      await t.v.pick(1);
      expect([t.written, t.v.state().open], change).toEqual([[], false]);
      await flush();
      t.v.show();
      n[change]++;
      expect(t.key("Enter"), change).toBe(false);
      expect([t.written, t.v.state().open], change).toEqual([[], false]);
      await flush();
      t.v.show();
      n[change]++;
      t.f.version = `${change} 2`;
      void t.v.refresh();
      expect(t.v.state().open, change).toBe(false);
    }
  });

  it("reads nothing without a sheet, a version, an editable file or the file", async () => {
    const a = setup();
    a.f.sheet = undefined;
    await a.v.refresh();
    a.f.sheet = "S";
    a.f.version = undefined;
    await a.v.refresh();
    a.f.version = "v1";
    a.f.editable = false;
    await a.v.refresh();
    expect(a.reads).toEqual([]);
    expect(await a.v.allows("S", 2, 1, "Blue")).toBe(true);
    const b = setup(rule(), { hasFile: () => false });
    await b.v.refresh();
    expect(b.reads).toEqual([]);
    expect(b.v.hasList()).toBe(false);
  });

  it("a failing or throwing read is no rule", async () => {
    const a = setup(() => Promise.reject(new Error("gone")));
    await a.v.refresh();
    expect(a.v.state().rule).toBeNull();
    const b = setup(() => {
      throw new Error("no host");
    });
    await b.v.refresh();
    expect(b.v.state().rule).toBeNull();
    expect(await b.v.allows("S", 2, 1, "Blue")).toBe(true);
  });

  it("stop: a value outside the list is refused with the rule's text, a listed one is allowed", async () => {
    const { v, notes } = setup(rule({ error: "Pick from the list" }));
    await v.refresh();
    expect(await v.allows("S", 2, 1, "Purple")).toBe(false);
    expect(notes).toEqual([["Pick from the list", "warn"]]);
    expect(await v.allows("S", 2, 1, "green")).toBe(true);
    expect(await v.allows("S", 2, 1, "")).toBe(true);
    expect(await v.allows("S", 2, 1, "=A1")).toBe(true);
  });

  it("\"Ignore blank\" off: an empty commit is refused with the rule's error (stop); on, it is allowed", async () => {
    const off = setup(rule({ allowBlank: false, error: "Required" }));
    expect(await off.v.allows("S", 2, 1, "")).toBe(false);
    expect(await off.v.allows("S", 2, 1, "  ")).toBe(false);
    expect(off.notes).toEqual([
      ["Required", "warn"],
      ["Required", "warn"],
    ]);
    const on = setup(rule({ allowBlank: true }));
    expect(await on.v.allows("S", 2, 1, "")).toBe(true);
    expect(on.notes).toEqual([]);
  });

  it("confirm: warning asks Yes / No / Cancel, information OK / Cancel, stop Retry / Cancel, with the rule's title and text", async () => {
    const asked: ListConfirm[] = [];
    let answer: ListConfirmAnswer = "yes";
    const confirm = (a: ListConfirm) => (asked.push(a), Promise.resolve(answer));
    const warn = setup(rule({ errorStyle: "warning", errorTitle: "Màu", error: "Not a colour" }), { confirm });
    expect(await warn.v.allows("S", 2, 1, "Purple")).toBe(true);
    answer = "no";
    expect(await warn.v.allows("S", 2, 1, "Purple")).toBe(false);
    answer = "cancel";
    expect(await warn.v.allows("S", 2, 1, "Purple")).toBe("cancel");
    expect(asked[0]).toEqual({ style: "warning", title: "Màu", message: "Not a colour", value: "Purple" });
    // A dialog answer replaces the toast.
    expect(warn.notes).toEqual([]);
    const info = setup(rule({ errorStyle: "information" }), { confirm });
    answer = "ok";
    expect(await info.v.allows("S", 2, 1, "Purple")).toBe(true);
    answer = "cancel";
    expect(await info.v.allows("S", 2, 1, "Purple")).toBe("cancel");
    expect(asked[3]).toEqual({ style: "information", title: null, message: "default", value: "Purple" });
    const stop = setup(rule({ allowBlank: false }), { confirm });
    answer = "retry";
    expect(await stop.v.allows("S", 2, 1, "")).toBe(false);
    // A stop rule never writes, whatever the dialog answers.
    answer = "yes";
    expect(await stop.v.allows("S", 2, 1, "Purple")).toBe(false);
    answer = "cancel";
    expect(await stop.v.allows("S", 2, 1, "Purple")).toBe("cancel");
    expect(asked[5].style).toBe("stop");
    // Listed values never ask.
    expect(await stop.v.allows("S", 2, 1, "Red")).toBe(true);
    expect(asked).toHaveLength(8);
  });

  it("a confirm that throws is a Cancel; a synchronous answer works too", async () => {
    const t = setup(rule({ errorStyle: "warning" }), {
      confirm: () => {
        throw new Error("no dialog");
      },
    });
    expect(await t.v.allows("S", 2, 1, "Purple")).toBe("cancel");
    const sync = setup(rule({ errorStyle: "information" }), { confirm: () => "ok" });
    expect(await sync.v.allows("S", 2, 1, "Purple")).toBe(true);
  });

  it("stop without its own text uses the default message", async () => {
    const { v, notes } = setup();
    await v.refresh();
    expect(await v.allows("S", 2, 1, "Purple")).toBe(false);
    expect(notes).toEqual([["default", "warn"]]);
  });

  it("warning and information allow the value; no error message accepts anything", async () => {
    const warn = setup(rule({ errorStyle: "warning" }));
    expect(await warn.v.allows("S", 2, 1, "Purple")).toBe(true);
    expect(warn.notes).toEqual([["default", "warn"]]);
    const info = setup(rule({ errorStyle: "information" }));
    expect(await info.v.allows("S", 2, 1, "Purple")).toBe(true);
    expect(info.notes).toEqual([["default", "ok"]]);
    const quiet = setup(rule({ showErrorMessage: false }));
    expect(await quiet.v.allows("S", 2, 1, "Purple")).toBe(true);
    expect(quiet.notes).toEqual([]);
  });

  it("a value missing from a truncated list is checked against the whole source by the host", async () => {
    const asked: Array<[string, number, number, string, OfficeLocale | undefined]> = [];
    const inSource = new Set(["sku-1500"]);
    const listAccepts = (sheet: string, row: number, col: number, value: string, locale?: OfficeLocale) => {
      asked.push([sheet, row, col, value, locale]);
      return Promise.resolve(inSource.has(value.toLowerCase()));
    };
    const { v, notes } = setup(rule({ truncated: true, error: "Not a code" }));
    // Without `listAccepts` a truncated list accepts anything (as before).
    expect(await v.allows("S", 2, 1, "Purple")).toBe(true);
    expect(notes).toEqual([]);
    const transport = { readValidationList: () => Promise.resolve(rule({ truncated: true, error: "Not a code" })), listAccepts };
    const w = createListValidation({ ...baseOptions(), transport, notify: (t, tone) => notes.push([t, tone]) });
    expect(await w.allows("S", 2, 1, " SKU-1500 ")).toBe(true);
    expect(await w.allows("S", 2, 1, "SKU-9999")).toBe(false);
    expect(notes).toEqual([["Not a code", "warn"]]);
    // A listed item, a blank and a formula are not asked about.
    expect(await w.allows("S", 2, 1, "green")).toBe(true);
    expect(await w.allows("S", 2, 1, "=A1")).toBe(true);
    expect(await w.allows("S", 2, 1, " ")).toBe(true);
    expect(asked).toEqual([
      ["S", 2, 1, "SKU-1500", "en"],
      ["S", 2, 1, "SKU-9999", "en"],
    ]);
  });

  it("formulas are allowed without a read; an empty value reads the rule (its blank setting)", async () => {
    const { v, reads } = setup();
    expect(v.allows("S", 2, 1, "=SUM(A1:A2)")).toBe(true);
    expect(v.allows("S", 2, 1, " =A1")).toBe(true);
    expect(reads).toEqual([]);
    expect(await v.allows("S", 2, 1, " ")).toBe(true);
    expect(reads).toEqual([["S", 2, 1, "en"]]);
  });

  it("reads a rule once per file version", async () => {
    const { v, f, reads } = setup();
    await v.refresh();
    await v.allows("S", 2, 1, "Purple");
    expect(reads).toHaveLength(1);
    f.version = "v2";
    await v.refresh();
    expect(reads).toHaveLength(2);
  });

  it("keeps at most the cache limit of cells, then starts over", async () => {
    const { v, reads } = setup();
    for (let r = 0; r < VALIDATION_CACHE_LIMIT; r++) await v.lookup("S", r, 0);
    await v.lookup("S", 0, 0);
    expect(reads).toHaveLength(VALIDATION_CACHE_LIMIT);
    await v.lookup("S", VALIDATION_CACHE_LIMIT, 0);
    await v.lookup("S", 0, 0);
    expect(reads).toHaveLength(VALIDATION_CACHE_LIMIT + 2);
  });

  it("announces changes and stops after unsubscribe", async () => {
    const { v, changes } = setup();
    await v.refresh();
    const n = changes.length;
    const seen: boolean[] = [];
    const off = v.onChange((s) => seen.push(s.open));
    v.show();
    off();
    v.close();
    expect(seen).toEqual([true]);
    expect(changes.length).toBeGreaterThan(n);
  });
});

describe("a check the user did not wait for", () => {
  it("shows its alert only while the editor waits; a text that was left is refused without one", async () => {
    let whose: "open" | "left" | "gone" = "open";
    const asked: string[] = [];
    const { v } = setup(rule({ errorStyle: "warning" }), { confirm: (a) => (asked.push(a.value), "yes") });
    const about: unknown[] = [];
    v.follow((...cell) => (about.push(cell), whose));
    expect(await v.allows("S", 2, 1, "Purple")).toBe(true);
    whose = "left";
    expect(await v.allows("S", 2, 1, "Black")).toBe(false);
    expect(await v.allows("S", 2, 1, "Red")).toBe(true);
    whose = "gone";
    expect(await v.allows("S", 2, 1, "White")).toBe("cancel");
    expect(asked).toEqual(["Purple"]);
    expect(about).toEqual([["S", 2, 1, "Purple"], ["S", 2, 1, "Black"], ["S", 2, 1, "White"]]);
  });

  it("a rule that never comes fails the check, so nothing is written, and is read again the next time", async () => {
    vi.useFakeTimers();
    try {
      const answers: Array<Promise<SpreadsheetValidationList | null>> = [new Promise(() => {}), Promise.resolve(rule())];
      const { v, reads } = setup(() => answers.shift()!);
      const failed = expect(v.allows("S", 2, 1, "Red")).rejects.toThrow("in time");
      await vi.advanceTimersByTimeAsync(IDLE_WAIT_MS + 1);
      await failed;
      expect(await v.allows("S", 2, 1, "Red")).toBe(true);
      expect(reads).toHaveLength(2);
    } finally {
      vi.useRealTimers();
    }
  });

  it("an alert may stay open for any time", async () => {
    vi.useFakeTimers();
    try {
      let answer!: (a: ListConfirmAnswer) => void;
      const { v } = setup(rule({ errorStyle: "warning" }), { confirm: () => new Promise((r) => (answer = r)) });
      const done = v.allows("S", 2, 1, "Purple");
      await vi.advanceTimersByTimeAsync(IDLE_WAIT_MS * 3);
      answer("yes");
      expect(await done).toBe(true);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("numbers in a list, in Vietnamese", () => {
  // As the host answers for 12.345, 12.346, 24999.75 shown with one decimal, and a date.
  const numbers = rule({ items: ["12,345", "12,346", "24.999,8", "05/01/2026", "Khác"], values: ["12,345", "12,346", "24999,75", "46027", "Khác"] });

  it("a typed number is compared by its value", () => {
    const ok = (value: string, locale: OfficeLocale = "vi") => listVerdict(numbers, value, locale).kind === "ok";
    // With a decimal comma, also with a zero more, a price by its number and as shown, a date, a text.
    for (const v of ["12,345", "12,346", "12,3460", "24999,75", "24.999,75", "24.999,8", "05/01/2026", "46027", "khác"]) expect([v, ok(v)]).toEqual([v, true]);
    // 12346, 12345 and others: not in the list, however the items look.
    for (const v of ["12.346", "12.345", "12345", "12,347", "24999,7", "46028"]) expect([v, ok(v)]).toEqual([v, false]);
    // The signs count, not the language beside them.
    expect([ok("12,3450", { language: "en", numbers: NUMBERS_VI_VN }), ok("12.345", { language: "en", numbers: NUMBERS_VI_VN })]).toEqual([true, false]);
  });

  it("in a text cell the digits are picked and checked as they stand", () => {
    // As the host answers for a cell with the format `@`.
    const digits = rule({ items: ["12,345", "1234"], values: ["12.345", "1234"] });
    expect(["12.345", "12,345", "1234", "12.3450"].map((v) => listVerdict(digits, v, "vi").kind)).toEqual(["ok", "ok", "ok", "refuse"]);
    expect(listVerdict(digits, "12345", "vi").kind).toBe("refuse");
    expect(listIndexOf(digits, "12.345", "vi")).toBe(0);
  });

  it("the list opens on the cell's number", () => {
    expect(["12,346", "24999,75", "46027", "Khác", "7"].map((v) => listIndexOf(numbers, v, "vi"))).toEqual([1, 2, 3, 4, 0]);
    // Texts that read as the same number.
    expect(listIndexOf(rule({ items: ["1.1", "1.10"], values: ["1.1", "1.10"] }), "1.10", "vi")).toBe(1);
    // A percentage cell shows the same number otherwise.
    expect(listIndexOf(rule({ items: ["1", "12%"], values: ["1", "0.12"] }), "12%", "vi")).toBe(1);
  });

  it("an edit picks up its own list: the pick and the check agree", async () => {
    const t = setup(numbers, { locale: () => "vi" });
    await t.v.refresh();
    await t.v.pick(0);
    expect(t.written).toEqual(["12,345"]);
    expect(await t.v.allows("S", 2, 1, "12,346")).toBe(true);
    expect(await t.v.allows("S", 2, 1, "12.346")).toBe(false);
  });
});

describe("rules that are no lists", () => {
  const other = (over: Partial<DataRule> = {}): CellRule => ({ range: "B3", rule: { ...newDataRule(), kind: "whole", formula1: "1", formula2: "9", ...over } });
  function withRule(found: CellRule | null, allowed: boolean | null | Error, over: Partial<ListValidationOptions> = {}) {
    const asked: unknown[] = [];
    const transport: ListValidationTransport = {
      readValidationList: async () => null,
      readCellRule: async () => found,
      cellAllows: async (...a) => {
        asked.push(a);
        if (allowed instanceof Error) throw allowed;
        return allowed;
      },
    };
    return { ...setup(null, { transport, defaultMessage: (list) => (list ? "no list value" : "not allowed"), ...over }), asked };
  }

  it("refuse what the host does not allow, with their own words or the app's", async () => {
    const t = withRule(other(), false);
    expect(await t.v.allows("S", 2, 1, "12")).toBe(false);
    expect(t.notes).toEqual([["not allowed", "warn"]]);
    expect(t.asked).toEqual([["S", 2, 1, "12", "en"]]);
    const own = withRule(other({ error: "1 to 9", errorStyle: "information" }), false);
    expect(await own.v.allows("S", 2, 1, "12")).toBe(true);
    expect(own.notes).toEqual([["1 to 9", "ok"]]);
  });

  it("ask with the rule's title and text", async () => {
    const asked: ListConfirm[] = [];
    const t = withRule(other({ error: "1 to 9", errorTitle: "Count", errorStyle: "warning" }), false, { confirm: (a) => (asked.push(a), "yes") });
    expect(await t.v.allows("S", 2, 1, "12")).toBe(true);
    expect(asked).toEqual([{ style: "warning", title: "Count", message: "1 to 9", value: "12" }]);
  });

  it("let through what is allowed, what cannot be told, and everything when they say nothing", async () => {
    for (const allowed of [true, null, new Error("gone")]) expect(await withRule(other(), allowed).v.allows("S", 2, 1, "x")).toBe(true);
    const silent = withRule(other({ showError: false }), false);
    expect(await silent.v.allows("S", 2, 1, "x")).toBe(true);
    expect(silent.asked).toEqual([]);
    expect(await withRule(null, false).v.allows("S", 2, 1, "x")).toBe(true);
  });

  it("show the input message of the active cell, of any kind", async () => {
    const t = withRule(other({ kind: "any", promptTitle: "Hi", prompt: "Type here" }), null);
    await t.v.refresh();
    await flush();
    expect(t.v.state().message).toEqual({ title: "Hi", text: "Type here" });
    t.f.active = { row: 9, col: 9 };
    const again = t.v.refresh();
    expect(t.v.state().message).toBeNull();
    await again;
    const hidden = withRule(other({ prompt: "x", showInput: false }), null);
    await hidden.v.refresh();
    await flush();
    expect(hidden.v.state().message).toBeNull();
  });
});
