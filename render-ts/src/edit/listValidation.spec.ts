// List validation, headless, over a fake transport: the active cell's rule, the list's keys,
// picking, the check of typed values against `errorStyle`, the cache and the pure rules.
import { describe, expect, it } from "vitest";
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
  const reads: Array<[string, number, number, string | undefined]> = [];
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
    const asked: Array<[string, number, number, string, string | undefined]> = [];
    const inSource = new Set(["sku-1500"]);
    const listAccepts = (sheet: string, row: number, col: number, value: string, locale?: string) => {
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
