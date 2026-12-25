// The function list and the argument hint over a fake host: a session draft, a focused field's
// caret, and the host's watches (draft → sync the caret, the session opening and closing, the
// match list changing) called by hand.
import { describe, expect, it, vi } from "vitest";
import type { CellEditorKey } from "./cellEditor.js";
import { FUNCTION_CATALOG } from "./functionCatalog.js";
import {
  argumentHint,
  createFormulaHintList,
  hintCompletion,
  hintItems,
  hintListOpen,
  hintMatches,
  type FormulaHintState,
  type HintAnchor,
} from "./formulaHintList.js";

function harness() {
  const h = {
    editing: null as { row: number; col: number } | null,
    draft: "",
    /** The focused field's caret (null: none). */
    caret: null as number | null,
    anchor: { left: 10, top: 32, width: 120 } as HintAnchor | null,
    placed: [] as number[],
  };
  const list = createFormulaHintList({
    session: { editing: () => h.editing, draft: () => h.draft, setDraft: (d) => (h.draft = d) },
    measure: () => ({ caret: h.caret, anchor: h.anchor }),
    placeCaret: (c) => {
      h.placed.push(c);
      h.caret = c;
      list.syncCaret();
    },
  });
  // The host's match watch: a new list highlights its first row.
  let last = "";
  const sync = () => {
    list.syncCaret();
    const names = list.matches().map((f) => f.name).join();
    if (names !== last) list.matchesChanged();
    last = names;
  };
  const open = (initial: string) => {
    h.editing = { row: 4, col: 0 };
    h.draft = initial;
    h.caret = initial.length;
    list.editingChanged(true);
    sync();
  };
  const close = () => {
    h.editing = null;
    list.editingChanged(false);
  };
  const type = (t: string) => {
    h.draft += t;
    h.caret = h.draft.length;
    sync();
  };
  const key = (k: string, init: Partial<CellEditorKey> = {}) => {
    const e = { key: k, preventDefault: vi.fn(), ...init };
    return { e, used: list.onKey(e) };
  };
  const names = () => (list.open() ? list.matches().map((f) => f.name) : []);
  const hint = () => argumentHint(list.formula(), list.open(), h.draft, list.state().caret, "en");
  const bold = () => hint()?.parts.filter((p) => p.current).map((p) => p.text) ?? [];
  return { h, list, open, close, type, key, names, hint, bold, sync };
}

describe("function hint list", () => {
  it("lists SUM first, ↓/↑ move and wrap, Tab inserts SUM(, the hint follows the commas", () => {
    const t = harness();
    t.open("=");
    expect(t.list.open()).toBe(false);
    t.type("SUM");
    expect(t.names()[0]).toBe("SUM");
    expect(t.key("ArrowDown").used).toBe(true);
    expect(t.list.matches()[t.list.state().index].name).toBe("SUMIF");
    t.key("ArrowUp");
    expect(t.list.state().index).toBe(0);
    t.key("ArrowUp");
    expect(t.list.state().index).toBe(t.list.matches().length - 1);
    t.key("ArrowDown");
    const tab = t.key("Tab");
    expect(tab.used).toBe(true);
    expect(tab.e.preventDefault).toHaveBeenCalled();
    expect(t.h.draft).toBe("=SUM(");
    expect(t.list.state().caret).toBe(5);
    expect(t.h.placed).toEqual([5]);
    expect(t.list.open()).toBe(false);
    expect(t.bold()).toEqual(["number1"]);
    t.type("A1,");
    expect(t.bold()).toEqual(["number2, …"]);
    t.type("B1)");
    expect(t.hint()).toBeNull();
    // Closed list: Enter is the editor's (commit).
    expect(t.key("Enter").used).toBe(false);
  });

  it("Escape closes the list only and keeps editing; a changed draft opens it again; Enter picks the highlighted one", () => {
    const t = harness();
    t.open("=");
    t.type("XLO");
    expect(t.names()).toEqual(["XLOOKUP"]);
    const esc = t.key("Escape");
    expect(esc.used).toBe(true);
    expect(esc.e.preventDefault).toHaveBeenCalled();
    expect(t.list.open()).toBe(false);
    expect(t.list.state().dismissed).toBe("=XLO");
    expect(t.h.editing).not.toBeNull();
    // Closed: the next Esc is the editor's (cancel).
    expect(t.key("Escape").used).toBe(false);
    t.type("O");
    expect(t.names()).toEqual(["XLOOKUP"]);
    expect(t.key("Enter").used).toBe(true);
    expect(t.h.draft).toBe("=XLOOKUP(");
  });

  it("Shift+Tab, Shift+Enter, modifiers and other keys are not the list's; nor anything while an IME composes", () => {
    const t = harness();
    t.open("=");
    t.type("SUM");
    expect(t.key("Tab", { shiftKey: true }).used).toBe(false);
    expect(t.key("Enter", { shiftKey: true }).used).toBe(false);
    for (const mod of ["metaKey", "ctrlKey", "altKey"] as const) expect(t.key("ArrowDown", { [mod]: true }).used).toBe(false);
    expect(t.key("ArrowDown", { isComposing: true }).used).toBe(false);
    expect(t.key("ArrowDown", { keyCode: 229 }).used).toBe(false);
    expect(t.key("ArrowLeft").used).toBe(false);
    expect(t.key("a").used).toBe(false);
    expect(t.list.state().index).toBe(0);
    expect(t.h.draft).toBe("=SUM");
  });

  it("the highlight goes back to the first row when the matches change; a hover sets it", () => {
    const t = harness();
    t.open("=");
    t.type("S");
    t.key("ArrowDown");
    t.key("ArrowDown");
    expect(t.list.state().index).toBe(2);
    t.type("U");
    expect(t.list.state().index).toBe(0);
    t.list.setIndex(2);
    expect(t.list.accept()).toBe(true);
    expect(t.h.draft).toBe("=SUM(");  // SU: SUBSTITUTE, SUBTOTAL, SUM, SUMIF, … (alphabetical)
  });

  it("accept(i) picks row i; nothing to accept without a completion or past the list", () => {
    const t = harness();
    t.open("=");
    t.type("RO");
    expect(t.names().slice(0, 3)).toEqual(["ROUND", "ROUNDDOWN", "ROUNDUP"]);
    expect(t.list.accept(99)).toBe(false);
    expect(t.list.accept(1)).toBe(true);
    expect(t.h.draft).toBe("=ROUNDDOWN(");
    expect(t.bold()).toEqual(["number"]);
    t.type("A1,");
    expect(t.bold()).toEqual(["num_digits"]);
    expect(t.list.accept(0)).toBe(false);
  });

  it("completes at the caret, not at the end (the formula bar's field)", () => {
    const t = harness();
    t.open("=");
    t.type("1+SUM+2");
    t.h.caret = 6;
    t.sync();
    expect(t.names()[0]).toBe("SUM");
    t.list.accept();
    expect(t.h.draft).toBe("=1+SUM(+2");
    expect(t.list.state().caret).toBe(7);
  });

  it("stays quiet in a plain value, inside a string, and without a session", () => {
    const t = harness();
    t.open("s");
    t.type("um");
    expect(t.list.open()).toBe(false);
    expect(t.hint()).toBeNull();
    t.h.draft = '="SU';
    t.h.caret = 4;
    t.sync();
    expect(t.list.open()).toBe(false);
    t.close();
    t.h.draft = "=SU";
    expect(t.list.formula()).toBe(false);
    expect(t.list.open()).toBe(false);
  });

  it("the session opening or closing starts over: no Esc-closed draft, first row; closed, no anchor", () => {
    const t = harness();
    t.open("=");
    t.type("SUM");
    t.key("ArrowDown");
    t.key("Escape");
    const seen: FormulaHintState[] = [];
    t.list.onChange((s) => seen.push(s));
    t.close();
    expect(t.list.state()).toMatchObject({ dismissed: null, index: 0, anchor: null });
    t.open("=SU");
    expect(t.list.open()).toBe(true);
    expect(t.list.state().anchor).toEqual({ left: 10, top: 32, width: 120 });
    expect(seen.length).toBeGreaterThan(0);
  });

  it("caret moves sync only while a session is open; a field without a caret uses the draft's end", () => {
    const t = harness();
    t.open("=SUM(A1,");
    t.h.caret = 5;
    t.list.caretMoved();
    expect(t.list.state().caret).toBe(5);
    expect(t.bold()).toEqual(["number1"]);
    t.h.caret = null;
    t.list.caretMoved();
    expect(t.list.state().caret).toBe(8);
    t.close();
    t.h.caret = 1;
    t.list.caretMoved();
    expect(t.list.state().caret).toBe(8);
  });

  it("an empty catalogue offers nothing", () => {
    const list = createFormulaHintList({
      session: { editing: () => ({ row: 0, col: 0 }), draft: () => "=SU", setDraft: () => {} },
      measure: () => ({ caret: 3, anchor: null }),
      placeCaret: () => {},
      catalog: [],
    });
    list.syncCaret();
    expect(list.completion()).not.toBeNull();
    expect(list.open()).toBe(false);
  });
});

describe("hint derivations", () => {
  it("hintCompletion, hintMatches, hintListOpen, hintItems", () => {
    expect(hintCompletion(false, "=SU", 3)).toBeNull();
    const c = hintCompletion(true, "=SU", 3);
    expect(c?.prefix).toBe("SU");
    const m = hintMatches(c);
    expect(m.map((f) => f.name).slice(0, 2)).toEqual(["SUBSTITUTE", "SUBTOTAL"]);
    expect(hintMatches(null)).toEqual([]);
    expect(hintMatches(c, FUNCTION_CATALOG.filter((f) => f.name === "SUMIF")).map((f) => f.name)).toEqual(["SUMIF"]);
    expect(hintListOpen(m, null, "=SU")).toBe(true);
    expect(hintListOpen(m, "=SU", "=SU")).toBe(false);
    expect(hintListOpen(m, "=S", "=SU")).toBe(true);
    expect(hintListOpen([], null, "=SU")).toBe(false);
    const items = hintItems(m.slice(1, 2), "en");
    expect(items).toEqual([{ name: "SUBTOTAL", text: expect.any(String) }]);
    expect(hintItems(m.slice(1, 2), "vi")[0].text).not.toBe(items[0].text);
  });

  it("argumentHint is quiet while the list is open or outside a formula, and unknown functions give none", () => {
    expect(argumentHint(true, false, "=SUM(A1,", 8, "en")?.parts.find((p) => p.current)?.text).toBe("number2, …");
    expect(argumentHint(true, true, "=SUM(A1,", 8, "en")).toBeNull();
    expect(argumentHint(false, false, "=SUM(A1,", 8, "en")).toBeNull();
    expect(argumentHint(true, false, "=NOPE(A1,", 9, "en")).toBeNull();
  });
});

describe("table names and Table[ column names", () => {
  const TABLES = [
    { name: "Sales", columns: ["Item", "Qty", "Giá trị", "a#b"] },
    { name: "SalesOld", columns: ["Item"] },
    { name: "Costs" },
  ];
  function host(draft: string) {
    const h = { draft, caret: draft.length };
    const list = createFormulaHintList({
      session: { editing: () => ({ row: 0, col: 0 }), draft: () => h.draft, setDraft: (d) => (h.draft = d) },
      measure: () => ({ caret: h.caret, anchor: null }),
      placeCaret: (c) => {
        h.caret = c;
        list.syncCaret();
      },
      tables: () => TABLES,
    });
    list.syncCaret();
    return { h, list };
  }

  it("offers tables with the functions; choosing one inserts Name[", () => {
    const t = host("=SUM(Sal");
    expect(t.list.matches().map((m) => [m.name, m.kind])).toEqual([
      ["Sales", "table"],
      ["SalesOld", "table"],
    ]);
    expect(t.list.accept(0)).toBe(true);
    expect(t.h.draft).toBe("=SUM(Sales[");
    expect(t.h.caret).toBe(11);
    // Functions that start with the prefix come first.
    const s = host("=CO");
    const names = s.list.matches().map((m) => m.name);
    expect(names).toHaveLength(8);
    expect(names[0]).not.toBe("Costs");
    expect(names[7]).toBe("Costs");
  });

  it("inside Name[ offers its columns; choosing one inserts Col]", () => {
    const t = host("=SUM(Sales[");
    expect(t.list.matches().map((m) => m.name)).toEqual(["Item", "Qty", "Giá trị", "a#b"]);
    const q = host("=SUM(sales[q");
    expect(q.list.matches().map((m) => m.name)).toEqual(["Qty"]);
    expect(q.list.accept()).toBe(true);
    expect(q.h.draft).toBe("=SUM(sales[Qty]");
    // [@ this-row form, Unicode names, escaped special characters.
    const g = host("=Sales[@Gi");
    expect(g.list.matches().map((m) => m.name)).toEqual(["Giá trị"]);
    g.list.accept();
    expect(g.h.draft).toBe("=Sales[@Giá trị]");
    const e = host("=Sales[a");
    e.list.accept(e.list.matches().findIndex((m) => m.name === "a#b"));
    expect(e.h.draft).toBe("=Sales[a'#b]");
    // Closed brackets, unknown tables, text: nothing.
    expect(host("=Sales[Qty]").list.matches().map((m) => m.kind)).not.toContain("column");
    expect(host("=Nope[").list.matches()).toEqual([]);
    expect(host('="Sales[').list.matches()).toEqual([]);
  });

  it("without the tables option nothing changes", () => {
    const list = createFormulaHintList({
      session: { editing: () => ({ row: 0, col: 0 }), draft: () => "=Sal", setDraft: () => {} },
      measure: () => ({ caret: 4, anchor: null }),
      placeCaret: () => {},
    });
    list.syncCaret();
    expect(list.matches().every((m) => !m.kind)).toBe(true);
  });
});
