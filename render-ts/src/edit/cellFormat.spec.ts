// The cell format, headless: the bar's rules (presets, entries, actions, the readout patch) and
// its state over a fake transport and writer (readout, late answers, writes with undo, the
// painter, the custom code dialog, the keys).
import { NUMBERS_VI_VN } from "./numberLocale.js";
import { describe, expect, it } from "vitest";
import {
  BORDER_PRESETS,
  cellFormatAction,
  cellStyleLabelKey,
  createCellFormat,
  CUSTOM_NUMBER,
  DATE_CODES,
  DATE_SEED,
  H_ALIGNS,
  hAlignIcon,
  NUMBER_CODES,
  NUMBER_PRESETS,
  numberCodeProblem,
  numberEntry,
  numberKindOf,
  patchedCellFormat,
  shortDateCode,
  sameNumberCode,
  V_ALIGNS,
  vAlignIcon,
  type CellFormatOptions,
} from "./cellFormat.js";
import type { EditStep } from "./editHistory.js";
import type { CellFormatTransport, FormatAction, SpreadsheetCellFormat, SpreadsheetFormatResult } from "./editTransport.js";
import type { EditOpsKey } from "./editOps.js";

const base: SpreadsheetCellFormat = {
  fontName: "Times New Roman",
  fontSize: 13,
  bold: true,
  italic: false,
  underline: false,
  strike: false,
  fontColor: "C00000",
  fill: null,
  hAlign: "center",
  vAlign: "bottom",
  wrap: false,
  numFormat: '#,##0;(#,##0);"-"',
  numberKind: "accounting",
  merged: null,
  cellStyle: "Good",
  styles: [
    { name: "Normal", builtin: true, bold: false, size: 11, fontColor: null, fill: null, underlined: false },
    { name: "Good", builtin: true, bold: false, size: 11, fontColor: "006100", fill: "C6EFCE", underlined: false },
    { name: "Ghi chú", builtin: false, bold: false, size: 11, fontColor: null, fill: "00B050", underlined: false },
  ],
};

describe("cell format rules", () => {
  it("maps controls to actions on the readout", () => {
    expect(cellFormatAction("bold", undefined, base)).toEqual({ kind: "style", style: { bold: false } });
    expect(cellFormatAction("italic", undefined, base)).toEqual({ kind: "style", style: { italic: true } });
    expect(cellFormatAction("strike", undefined, null)).toEqual({ kind: "style", style: { strike: true } });
    expect(cellFormatAction("wrap", undefined, { ...base, wrap: true })).toEqual({ kind: "style", style: { wrap: false } });
    expect(cellFormatAction("size", "10,5", base)).toEqual({ kind: "style", style: { size: 10.5 } });
    expect(cellFormatAction("size", "10.3", base)).toEqual({ kind: "style", style: { size: 10.5 } });
    expect(cellFormatAction("size", "abc", base)).toBeNull();
    expect(cellFormatAction("size", "0", base)).toBeNull();
    expect(cellFormatAction("size", "410", base)).toBeNull();
    expect(cellFormatAction("font", "  Arial ", base)).toEqual({ kind: "style", style: { font: "Arial" } });
    expect(cellFormatAction("font", "   ", base)).toBeNull();
    expect(cellFormatAction("font", "x".repeat(40), base)).toEqual({ kind: "style", style: { font: "x".repeat(31) } });
    expect(cellFormatAction("fontColor", "", base)).toEqual({ kind: "style", style: { font_color: "auto" } });
    expect(cellFormatAction("fontColor", undefined, base)).toBeNull();
    expect(cellFormatAction("fill", "", base)).toEqual({ kind: "style", style: { fill: "none" } });
    expect(cellFormatAction("fill", "FFFF00", base)).toEqual({ kind: "style", style: { fill: "FFFF00" } });
    expect(cellFormatAction("align", "right", base)).toEqual({ kind: "style", style: { align: "right" } });
    expect(cellFormatAction("align", undefined, base)).toBeNull();
    expect(cellFormatAction("valign", "top", base)).toEqual({ kind: "style", style: { valign: "top" } });
    expect(cellFormatAction("borders", "thickOutside", base)).toEqual({ kind: "border", preset: "thickOutside" });
    expect(cellFormatAction("borders", undefined, base)).toBeNull();
    expect(cellFormatAction("number", "accounting2", base)).toEqual({ kind: "number", preset: "accounting2" });
    expect(cellFormatAction("decimalsUp", undefined, base)).toEqual({ kind: "decimals", delta: 1 });
    expect(cellFormatAction("decimalsDown", undefined, base)).toEqual({ kind: "decimals", delta: -1 });
    expect(cellFormatAction("thousands", undefined, base)).toEqual({ kind: "thousands" });
    expect(cellFormatAction("cellStyle", "Bad", base)).toEqual({ kind: "cellStyle", name: "Bad" });
    expect(cellFormatAction("cellStyle", "", base)).toBeNull();
    expect(cellFormatAction("merge", undefined, base)).toEqual({ kind: "merge" });
    expect(cellFormatAction("merge", undefined, { ...base, merged: { firstRow: 0, firstCol: 0, lastRow: 1, lastCol: 1 } })).toEqual({ kind: "unmerge" });
    expect(cellFormatAction("clear", undefined, base)).toEqual({ kind: "clear" });
    expect(cellFormatAction("painter", undefined, base)).toBeNull();
    expect(cellFormatAction("nope", undefined, base)).toBeNull();
  });

  it("writes number codes; the custom entry never writes by itself", () => {
    expect(cellFormatAction("number", "code:#,##0", base)).toEqual({ kind: "style", style: { num_format: "#,##0" } });
    expect(cellFormatAction("number", 'code:#,##0 "₫"', base)).toEqual({ kind: "style", style: { num_format: '#,##0 "₫"' } });
    expect(cellFormatAction("number", CUSTOM_NUMBER, base)).toBeNull();
    expect(cellFormatAction("number", undefined, base)).toBeNull();
    for (const d of DATE_CODES) expect(cellFormatAction("date", `code:${d.code}`, base)).toEqual({ kind: "style", style: { num_format: d.code } });
    expect(cellFormatAction("date", CUSTOM_NUMBER, base)).toBeNull();
  });

  it("patches the readout at once", () => {
    expect(patchedCellFormat(base, { kind: "style", style: { bold: false, fill: "FFFF00", font_color: "auto" } })).toMatchObject({ bold: false, fill: "FFFF00", fontColor: null });
    expect(patchedCellFormat({ ...base, fill: "FFFF00" }, { kind: "style", style: { fill: "none", font_color: "00FF00" } })).toMatchObject({ fill: null, fontColor: "00FF00" });
    expect(patchedCellFormat(base, { kind: "style", style: { font: "Arial", size: 9, align: "left", valign: "top", wrap: true, strike: true, italic: true, underline: true } })).toMatchObject({
      fontName: "Arial",
      fontSize: 9,
      hAlign: "left",
      vAlign: "top",
      wrap: true,
      strike: true,
      italic: true,
      underline: true,
    });
    expect(patchedCellFormat(base, { kind: "number", preset: "percent" })?.numberKind).toBe("percent");
    expect(patchedCellFormat(base, { kind: "number", preset: "accounting2" })?.numberKind).toBe("accounting");
    expect(patchedCellFormat({ ...base, merged: { firstRow: 0, firstCol: 0, lastRow: 1, lastCol: 1 } }, { kind: "unmerge" })?.merged).toBeNull();
    // What the host works out (a merge, borders, decimals, a cell style, clear) waits for the next read.
    for (const a of [{ kind: "merge" }, { kind: "border", preset: "all" }, { kind: "decimals", delta: 1 }, { kind: "cellStyle", name: "Bad" }, { kind: "clear" }] as FormatAction[])
      expect(patchedCellFormat(base, a)).toBe(base);
    expect(patchedCellFormat(null, { kind: "clear" })).toBeNull();
  });

  it("reads back the number entry: codes first, accounting by decimals, custom as null", () => {
    expect(numberEntry(null)).toBe("general");
    expect(numberEntry({ numFormat: "General", numberKind: "general" })).toBe("general");
    expect(numberEntry({ numFormat: "#,##0", numberKind: "number" })).toBe("code:#,##0");
    expect(numberEntry({ numFormat: "#,##0.00", numberKind: "number" })).toBe("number");
    // Excel writes the space before the dong as an escaped one; it is the same format.
    expect(numberEntry({ numFormat: '#,##0\\ "₫"', numberKind: "number" })).toBe('code:#,##0 "₫"');
    expect(numberEntry({ numFormat: '#,##0;(#,##0);"-"', numberKind: "accounting" })).toBe("accounting");
    expect(numberEntry({ numFormat: '#,##0.00;(#,##0.00);"-"', numberKind: "accounting" })).toBe("accounting2");
    expect(numberEntry({ numFormat: "0.0%", numberKind: "percent" })).toBe("percent");
    expect(numberEntry({ numFormat: "dd/mm/yyyy", numberKind: "date" })).toBe("date");
    expect(numberEntry({ numFormat: "@", numberKind: "text" })).toBe("text");
    expect(numberEntry({ numFormat: "[$-409]dddd", numberKind: "custom" })).toBeNull();
    expect(numberKindOf("accounting2")).toBe("accounting");
    expect(numberKindOf("date")).toBe("date");
    expect(sameNumberCode('#,##0\\ "₫"', '#,##0 "₫"')).toBe(true);
    expect(sameNumberCode("#,##0", "#,##0.00")).toBe(false);
  });

  it("refuses a typed code Excel would refuse", () => {
    expect(numberCodeProblem("")).toBe("empty");
    expect(numberCodeProblem("   ")).toBe("empty");
    expect(numberCodeProblem('#,##0 "đ')).toBe("quote");
    expect(numberCodeProblem('#,##0 "đ"')).toBeNull();
    expect(numberCodeProblem('0\\"')).toBeNull();
    expect(numberCodeProblem("dd/mm/yyyy")).toBeNull();
    expect(DATE_CODES.every((d) => numberCodeProblem(d.code) === null)).toBe(true);
    expect(numberCodeProblem(DATE_SEED)).toBeNull();
  });

  it("offers the presets in menu order with icons and label keys", () => {
    expect(BORDER_PRESETS.map(([p]) => p)).toEqual(["bottom", "top", "left", "right", "none", "all", "outside", "thickOutside"]);
    expect(BORDER_PRESETS.every(([, icon, key]) => icon.startsWith("mdi:") && key.startsWith("fmt_border_"))).toBe(true);
    expect(NUMBER_PRESETS.map(([p]) => p)).toEqual(["general", "number", "accounting", "accounting2", "percent", "date", "text"]);
    expect(NUMBER_CODES.map(([c]) => c)).toEqual(["#,##0", '#,##0 "₫"']);
    expect(H_ALIGNS.map(([a]) => a)).toEqual(["left", "center", "right"]);
    expect(V_ALIGNS.map(([a]) => a)).toEqual(["top", "center", "bottom"]);
    expect(hAlignIcon("center")).toBe("mdi:format-align-center");
    expect(hAlignIcon("general")).toBe("mdi:format-align-left");
    expect(vAlignIcon("top")).toBe("mdi:format-vertical-align-top");
    expect(vAlignIcon("justify")).toBe("mdi:format-vertical-align-bottom");
    expect(DATE_CODES.find((d) => d.code === "dddd, d mmmm yyyy")).toMatchObject({ en: "Thursday, 5 March 2026", vi: "Thứ Năm, 5 Tháng Ba 2026" });
  });

  it("names built-in cell styles by key and custom ones by their own name", () => {
    expect(cellStyleLabelKey(base.styles[0])).toBe("fmt_style_normal");
    expect(cellStyleLabelKey({ name: "Heading 1", builtin: true })).toBe("fmt_style_heading1");
    expect(cellStyleLabelKey({ name: "Accent1", builtin: true })).toBeNull();
    expect(cellStyleLabelKey(base.styles[2])).toBeNull();
    expect(cellStyleLabelKey({ name: "Good", builtin: false })).toBeNull();
  });
});

const flush = () => new Promise((r) => setTimeout(r, 0));
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
const key = (k: string, over: Partial<EditOpsKey> = {}): EditOpsKey & { prevented: boolean } => {
  const e = { key: k, ctrlKey: false, metaKey: true, altKey: false, shiftKey: false, prevented: false, preventDefault: () => (e.prevented = true) };
  return Object.assign(e, over);
};

function setup(over: Partial<CellFormatOptions> = {}, read: (row: number, col: number) => Promise<SpreadsheetCellFormat> = async () => base) {
  const f = { editable: true, readOnly: false, editing: false, saving: false, sheet: "S" as string | undefined, file: true, active: { row: 1, col: 2 } };
  const log: string[] = [];
  const notes: Array<[string, unknown]> = [];
  const steps: EditStep[] = [];
  let version = 1;
  let result: Partial<SpreadsheetFormatResult> | null = { revisionId: "r1", cleared: 0 };
  let up: (() => void) | null = null;
  const transport: CellFormatTransport = {
    readCellFormat: (sheet, row, col, locale) => (log.push(`read ${sheet} ${row},${col} ${locale}`), read(row, col)),
    format: async (sheet, areas, action, b) => {
      log.push(`format ${sheet} ${JSON.stringify(areas)} ${JSON.stringify(action)} @${b}`);
      if (!result) throw new Error("refused");
      return { fileVersion: `v${++version}`, revisionId: null, cleared: 0, ...result };
    },
    previewNumberFormat: async (sheet, row, col, code, locale) => {
      log.push(`preview ${sheet} ${row},${col} ${code} ${locale}`);
      if (code === "bad") throw new Error("no");
      return { text: `(${code})`, sample: false };
    },
    revertOwnerEdit: async (id, b) => (log.push(`revert ${id} @${b}`), { fileVersion: `v${++version}`, revisionId: id }),
  };
  const c = createCellFormat({
    transport,
    writer: {
      send: async (call) => {
        try {
          return await call(`v${version}`);
        } catch {
          return null;
        }
      },
      record: (s) => steps.push(s),
    },
    hasFile: () => f.file,
    sheetName: () => f.sheet,
    locale: () => "vi",
    active: () => f.active,
    selection: () => ({ firstRow: 1, firstCol: 2, lastRow: 3, lastCol: 2 }),
    editable: () => f.editable,
    readOnly: () => f.readOnly,
    editing: () => f.editing,
    saving: () => f.saving,
    notify: (k, p) => notes.push([k, p]),
    onPointerUp: (fn) => {
      up = fn;
      log.push("listen");
      return () => {
        up = null;
        log.push("unlisten");
      };
    },
    readDelayMs: 5,
    ...over,
  });
  const changes: number[] = [];
  c.onChange(() => changes.push(changes.length));
  return {
    c,
    f,
    log,
    notes,
    steps,
    changes,
    pointerUp: () => up?.(),
    refuse: () => (result = null),
    result: (r: Partial<SpreadsheetFormatResult>) => (result = r),
  };
}

describe("shortDateCode", () => {
  it("gives Excel's short date per locale; Vietnamese keeps dd/mm/yyyy", () => {
    expect(shortDateCode("vi")).toBe("dd/mm/yyyy");
    expect(shortDateCode({ language: "en-US", numbers: { ...NUMBERS_VI_VN, dateSep: "." } })).toBe("dd.mm.yyyy");
    expect(shortDateCode("vi-VN")).toBe("dd/mm/yyyy");
    expect(shortDateCode("en")).toBe("m/d/yyyy");
    expect(shortDateCode("en-US")).toBe("m/d/yyyy");
    expect(shortDateCode("en_GB")).toBe("dd/mm/yyyy");
    expect(shortDateCode("de-DE")).toBe("dd.mm.yyyy");
    expect(shortDateCode("ja")).toBe("yyyy/mm/dd");
    expect(shortDateCode("ko-KR")).toBe("yyyy-mm-dd");
    expect(shortDateCode(undefined)).toBe(DATE_SEED);
    expect(shortDateCode("")).toBe(DATE_SEED);
    expect(shortDateCode("not a locale!")).toBe(DATE_SEED);
    // Locales outside the table follow Intl's order and separator.
    expect(shortDateCode("pl")).toMatch(/^(dd|mm|yyyy)[/.\- ]+(dd|mm|yyyy)[/.\- ]+(dd|mm|yyyy)$/);
    for (const l of ["vi", "en", "de", "ja", "pl", "sv"]) expect(numberCodeProblem(shortDateCode(l))).toBeNull();
  });
});

describe("createCellFormat", () => {
  it("reads the active cell's format after the delay, once for a burst of moves", async () => {
    const t = setup();
    expect(t.c.visible()).toBe(true);
    expect(t.c.disabled()).toBe(false);
    t.c.schedule();
    t.c.schedule();
    t.c.schedule();
    expect(t.log).toEqual([]);
    await wait(20);
    expect(t.log).toEqual(["read S 1,2 vi"]);
    expect(t.c.state().format).toBe(base);
  });

  it("drops a late answer and keeps the last readout on a failure", async () => {
    let n = 0;
    const answers: Array<(f: SpreadsheetCellFormat) => void> = [];
    const t = setup({}, () => {
      n++;
      if (n === 3) return Promise.reject(new Error("gone"));
      return new Promise((r) => answers.push(r));
    });
    const first = t.c.refresh();
    const second = t.c.refresh();
    answers[1]({ ...base, bold: false });
    answers[0](base);
    await Promise.all([first, second]);
    expect(t.c.state().format?.bold).toBe(false);
    await t.c.refresh();
    expect(t.c.state().format?.bold).toBe(false);
  });

  it("reads nothing without a file, a sheet or an editable file", async () => {
    const t = setup();
    t.f.file = false;
    await t.c.refresh();
    t.f.file = true;
    t.f.sheet = undefined;
    await t.c.refresh();
    t.f.sheet = "S";
    t.f.editable = false;
    await t.c.refresh();
    expect(t.log).toEqual([]);
    expect(t.c.visible()).toBe(false);
  });

  it("writes an action on every selected area, patches at once and records one undo step", async () => {
    const t = setup({ selections: () => [{ firstRow: 0, firstCol: 0, lastRow: 0, lastCol: 1 }, { firstRow: 4, firstCol: 4, lastRow: 5, lastCol: 4 }] });
    await t.c.refresh();
    t.log.length = 0;
    const p = t.c.run("bold");
    expect(t.c.state().format?.bold).toBe(false);
    expect(await p).toBe(true);
    expect(t.log).toEqual(['format S [{"firstRow":0,"firstCol":0,"lastRow":0,"lastCol":1},{"firstRow":4,"firstCol":4,"lastRow":5,"lastCol":4}] {"kind":"style","style":{"bold":false}} @v1']);
    expect(t.steps).toHaveLength(1);
    expect(t.steps[0]).toMatchObject({ sheet: "S", cells: [] });
    expect(await t.steps[0].replay!("before")).toBe(true);
    expect(await t.steps[0].replay!("after")).toBe(true);
    expect(t.log.slice(1)).toEqual(["revert r1 @v2", 'format S [{"firstRow":0,"firstCol":0,"lastRow":0,"lastCol":1},{"firstRow":4,"firstCol":4,"lastRow":5,"lastCol":4}] {"kind":"style","style":{"bold":false}} @v3']);
  });

  it("puts the readout back when the write is refused; no step without a revision", async () => {
    const t = setup();
    await t.c.refresh();
    t.refuse();
    expect(await t.c.run("italic")).toBe(false);
    expect(t.c.state().format).toBe(base);
    expect(t.steps).toHaveLength(0);
    t.result({ revisionId: null });
    expect(await t.c.run("italic")).toBe(true);
    expect(t.steps).toHaveLength(0);
  });

  it("reports the values a merge cleared", async () => {
    const t = setup();
    t.result({ revisionId: "r1", cleared: 3 });
    expect(await t.c.run("merge")).toBe(true);
    expect(t.notes).toEqual([["fmt_merged_cleared", { n: 3 }]]);
  });

  it("refuses while read-only or saving (with a notice) and while editing (silently)", async () => {
    const t = setup();
    t.f.readOnly = true;
    expect(t.c.disabled()).toBe(true);
    expect(await t.c.run("bold")).toBe(false);
    expect(t.notes).toEqual([["canvas_edit_busy_notice", undefined]]);
    t.f.readOnly = false;
    t.f.editing = true;
    expect(t.c.disabled()).toBe(true);
    expect(await t.c.run("bold")).toBe(false);
    t.f.editing = false;
    t.f.saving = true;
    expect(t.c.disabled()).toBe(false);
    expect(t.c.canEdit()).toBe(false);
    expect(await t.c.run("bold")).toBe(false);
    expect(t.notes.splice(1)).toEqual([["canvas_edit_busy_notice", undefined]]);
    t.f.saving = false;
    t.f.sheet = undefined;
    expect(await t.c.run("bold")).toBe(false);
    expect(t.notes).toHaveLength(1);
    expect(t.log).toEqual([]);
  });

  it("arms the painter on the selection and applies its formats on the next pointer release", async () => {
    const t = setup();
    expect(await t.c.run("painter")).toBe(false);
    expect(t.c.state().painter).toEqual({ firstRow: 1, firstCol: 2, lastRow: 3, lastCol: 2 });
    expect(t.notes).toEqual([["fmt_painter_armed", undefined]]);
    t.pointerUp();
    // The paste waits for the grid's own release to settle the selection.
    await flush();
    expect(t.c.state().painter).toBeNull();
    await flush();
    expect(t.log).toEqual(["listen", "unlisten", 'format S [{"firstRow":1,"firstCol":2,"lastRow":3,"lastCol":2}] {"kind":"copyFormat","from":{"firstRow":1,"firstCol":2,"lastRow":3,"lastCol":2}} @v1']);
  });

  it("a release on the painter's own button that lets it go pastes nothing", async () => {
    const t = setup();
    await t.c.run("painter");
    // The second click: its pointer release comes first, then the click lets the painter go.
    t.pointerUp();
    await t.c.run("painter");
    await flush();
    await flush();
    expect(t.c.state().painter).toBeNull();
    expect(t.log).toEqual(["listen", "unlisten"]);
  });

  it("locked (double-click): stays on across pastes until another click on the painter, or Esc", async () => {
    const t = setup();
    // A double-click: click, click, then the double-click locks it.
    await t.c.run("painter");
    t.pointerUp();
    await t.c.run("painter");
    t.pointerUp();
    await t.c.run("painter", "lock");
    await flush();
    expect(t.c.state()).toMatchObject({ painter: { firstRow: 1, firstCol: 2, lastRow: 3, lastCol: 2 }, painterLocked: true });
    for (let i = 0; i < 3; i++) {
      t.pointerUp();
      await flush();
      await flush();
    }
    expect(t.c.state().painterLocked).toBe(true);
    expect(t.log.filter((l) => l.startsWith("format"))).toHaveLength(3);
    // Another click on the painter lets it go; its own release pastes nothing.
    t.pointerUp();
    await t.c.run("painter");
    await flush();
    expect(t.c.state()).toMatchObject({ painter: null, painterLocked: false });
    expect(t.log.filter((l) => l.startsWith("format"))).toHaveLength(3);
    // Esc lets a locked painter go too.
    await t.c.run("painter", "lock");
    const esc = key("Escape", { metaKey: false });
    expect(t.c.handleKey(esc)).toBe(false);
    expect(t.c.state()).toMatchObject({ painter: null, painterLocked: false });
    t.pointerUp();
    await flush();
    expect(t.log.filter((l) => l.startsWith("format"))).toHaveLength(3);
    // Never locks read-only.
    t.f.readOnly = true;
    await t.c.run("painter", "lock");
    expect(t.c.state().painter).toBeNull();
  });

  it("lets the painter go on a second click, on Esc (not handled) and on dispose; never arms read-only", async () => {
    const t = setup();
    await t.c.run("painter");
    await t.c.run("painter");
    expect(t.c.state().painter).toBeNull();
    await t.c.run("painter");
    const esc = key("Escape", { metaKey: false });
    expect(t.c.handleKey(esc)).toBe(false);
    expect(esc.prevented).toBe(false);
    expect(t.c.state().painter).toBeNull();
    await t.c.run("painter");
    t.c.dispose();
    expect(t.c.state().painter).toBeNull();
    expect(t.log).toEqual(["listen", "unlisten", "listen", "unlisten", "listen", "unlisten"]);
    expect(t.c.state().painterLocked).toBe(false);
    t.f.readOnly = true;
    await t.c.run("painter");
    expect(t.c.state().painter).toBeNull();
    // Without a pointer port the painter arms but never applies.
    const bare = setup({ onPointerUp: undefined });
    await bare.c.run("painter");
    expect(bare.c.state().painter).not.toBeNull();
  });

  it("opens the custom code dialog on the cell's code, the date seed off dates, and applies a code", async () => {
    const t = setup();
    expect(await t.c.run("number", CUSTOM_NUMBER)).toBe(false);
    expect(t.c.state().customCode).toBe("General");
    t.c.closeCustom();
    await t.c.refresh();
    await t.c.run("number", CUSTOM_NUMBER);
    expect(t.c.state().customCode).toBe(base.numFormat);
    await t.c.run("date", CUSTOM_NUMBER);
    expect(t.c.state().customCode).toBe(DATE_SEED);
    t.c.closeCustom();
    expect(t.c.state().customCode).toBeNull();
    const dated = setup({}, async () => ({ ...base, numFormat: "d mmm yyyy", numberKind: "date" }));
    await dated.c.refresh();
    await dated.c.run("date", CUSTOM_NUMBER);
    expect(dated.c.state().customCode).toBe("d mmm yyyy");
    await t.c.run("number", CUSTOM_NUMBER);
    t.log.length = 0;
    expect(await t.c.applyCustom("0.000")).toBe(true);
    expect(t.c.state().customCode).toBeNull();
    expect(t.log).toEqual(['format S [{"firstRow":1,"firstCol":2,"lastRow":3,"lastCol":2}] {"kind":"style","style":{"num_format":"0.000"}} @v1']);
    t.f.readOnly = true;
    t.c.openCustom();
    expect(t.c.state().customCode).toBeNull();
  });

  it("previews a code on the active cell; null without a file or sheet, or on a failure", async () => {
    const t = setup();
    expect(await t.c.previewCode("0.0")).toEqual({ text: "(0.0)", sample: false });
    expect(await t.c.previewCode("bad")).toBeNull();
    t.f.sheet = undefined;
    expect(await t.c.previewCode("0.0")).toBeNull();
    t.f.sheet = "S";
    t.f.file = false;
    expect(await t.c.previewCode("0.0")).toBeNull();
    expect(t.log).toEqual(["preview S 1,2 0.0 vi", "preview S 1,2 bad vi"]);
  });

  it("runs the format keys (default prevented) and leaves other keys, editors and read-only files alone", async () => {
    const t = setup();
    await t.c.refresh();
    t.log.length = 0;
    const b = key("b");
    expect(t.c.handleKey(b)).toBe(true);
    expect(b.prevented).toBe(true);
    expect(t.c.handleKey(key("$", { shiftKey: true, code: "Digit4" }))).toBe(true);
    await flush();
    expect(t.log).toEqual(['format S [{"firstRow":1,"firstCol":2,"lastRow":3,"lastCol":2}] {"kind":"style","style":{"bold":false}} @v1', 'format S [{"firstRow":1,"firstCol":2,"lastRow":3,"lastCol":2}] {"kind":"number","preset":"accounting"} @v2']);
    const v = key("v");
    expect(t.c.handleKey(v)).toBe(false);
    expect(v.prevented).toBe(false);
    t.f.editing = true;
    expect(t.c.handleKey(key("b"))).toBe(false);
    t.f.editing = false;
    t.f.editable = false;
    expect(t.c.handleKey(key("b"))).toBe(false);
    // Read-only: the key is taken (default prevented) and refused at once: no patch, no write.
    t.f.editable = true;
    t.f.readOnly = true;
    t.log.length = 0;
    const before = t.c.state();
    const i = key("i");
    expect(t.c.handleKey(i)).toBe(true);
    expect(i.prevented).toBe(true);
    expect(t.c.state()).toBe(before);
    await flush();
    expect(t.notes).toEqual([["canvas_edit_busy_notice", undefined]]);
    expect(t.log).toEqual([]);
    // Every format key alike.
    expect(t.c.handleKey(key("!", { shiftKey: true, code: "Digit1" }))).toBe(true);
    expect(t.notes).toHaveLength(2);
    expect(t.log).toEqual([]);
  });

  it("the date dialog starts on the locale's short date on a non-date cell, or the host's seed", async () => {
    const en = setup({ locale: () => "en-US" });
    await en.c.run("date", CUSTOM_NUMBER);
    expect(en.c.state().customCode).toBe("m/d/yyyy");
    const vi = setup();
    await vi.c.run("date", CUSTOM_NUMBER);
    expect(vi.c.state().customCode).toBe("dd/mm/yyyy");
    const host = setup({ dateSeed: () => "yyyy-mm-dd" });
    await host.c.run("date", CUSTOM_NUMBER);
    expect(host.c.state().customCode).toBe("yyyy-mm-dd");
    // A date cell keeps its own code.
    const dated = setup({ locale: () => "en" }, async () => ({ ...base, numFormat: "d mmm yyyy", numberKind: "date" }));
    await dated.c.refresh();
    await dated.c.run("date", CUSTOM_NUMBER);
    expect(dated.c.state().customCode).toBe("d mmm yyyy");
  });

  it("announces changes and stops announcing after unsubscribe", async () => {
    const t = setup();
    const seen: Array<string | null> = [];
    const off = t.c.onChange((s) => seen.push(s.customCode));
    t.c.openCustom();
    off();
    t.c.closeCustom();
    expect(seen).toEqual(["General"]);
    expect(t.changes.length).toBe(2);
  });

  it("dispose stops a pending read", async () => {
    const t = setup();
    t.c.schedule();
    t.c.dispose();
    await wait(20);
    expect(t.log).toEqual([]);
  });
});
