/**
 * Part of amba-office-render (the source of this module).
 *
 * Clipboard contents as a block of cells for the canvas grid's paste.
 *
 * - `text/html` from Excel, Google Sheets, Numbers or other spreadsheet apps: the first `<table>`; each
 *   cell's value (Excel's `x:num`, Sheets' `data-sheets-value`, else the shown text), its
 *   format from the `<style>` classes, inline styles and `<b>/<i>/<u>` (bold, italic,
 *   underline, font, size, colours, fill, number format from `mso-number-format` or
 *   `data-sheets-numberformat`, alignment, wrap, borders) and `colspan`/`rowspan` merges.
 * - `text/plain`: TSV as Excel writes it (quoted cells may hold tabs, line breaks and `""`).
 *
 * Values are what typing them reproduces (`'` before text that would read as a formula). A number
 * the HTML names (`x:num`, `data-sheets-value`) comes as `raw` too: `12.345` is typed for 12345 in Vietnamese;
 * numbers with the locale's thousands separators become plain numbers. Dates, times and
 * percentages are read by Rust in the viewer's locale, like typed input.
 */
import type { PasteBorderLine, PasteStyle, SpreadsheetArea } from "./pasteTypes.js";

export interface PasteBlockCell {
  value: string;
  /** The number the source says the cell has: typing `value` may read as another one. */
  raw?: number;
  style?: PasteStyle;
}

/** A rectangular block; `cells[r][c]` is null inside a merge (not its top-left). */
export interface PasteBlock {
  rows: number;
  cols: number;
  cells: Array<Array<PasteBlockCell | null>>;
  /** Merged areas relative to the block's top-left. */
  merges: SpreadsheetArea[];
  /** Whether formats came with it (HTML). */
  styled: boolean;
  /** Column widths in px when the HTML gave all of them (`<col>` or the first row's `width`). */
  colWidths?: number[];
}

// ─── Values ───

const DAY_FIRST = /^vi/i;

/** `1,234.5` (en) or `1.234,5` (vi) as `1234.5`; null when it is not such a number. */
export function localeNumber(text: string, locale: string): string | null {
  const t = text.trim().replace(/ /g, " ");
  const vi = DAY_FIRST.test(locale);
  const [group, dec] = vi ? ["\\.", ","] : [",", "\\."];
  const neg = /^\((.*)\)$/.exec(t);
  const body = neg ? neg[1] : t;
  const re = new RegExp(`^([-+]?)(\\d{1,3}(?:${group}\\d{3})+|\\d+)(?:${dec}(\\d+))?$`);
  const m = re.exec(body);
  if (!m) return null;
  const grouped = m[2].length > 3 && !/^\d+$/.test(m[2]);
  // A bare "1,5" in vi is a decimal; a bare "12" is no grouping change at all.
  if (!grouped && !m[3]) return null;
  const int = m[2].replace(/[.,\s]/g, "");
  const sign = neg ? "-" : m[1] === "-" ? "-" : "";
  return `${sign}${int}${m[3] ? `.${m[3]}` : ""}`;
}

/**
 * What typing reproduces a pasted text: `'` before a formula-like text and before a code with
 * leading zeros (`0123`, which would lose them as a number). Every other number (`454,800`,
 * `1.000.000`, `(1,234)`, `12,5%`) goes to Rust unchanged: it reads them in the viewer's locale
 * (`parse_grouped_number`), the same rules as typing into a cell.
 */
export function inputOfText(text: string, _locale: string): string {
  if (text.startsWith("=") || text.startsWith("'")) return `'${text}`;
  if (/^0\d+$/.test(text.trim())) return `'${text.trim()}`;
  return text;
}

// ─── TSV ───

/** Excel's TSV: rows by line breaks, cells by tabs, `"…"` quotes with `""` inside. */
export function parseTsv(text: string): string[][] {
  const rows: string[][] = [];
  let row: string[] = [];
  let cell = "";
  let i = 0;
  const s = text.replace(/\r\n?/g, "\n");
  let atStart = true;
  while (i < s.length) {
    const ch = s[i];
    if (atStart && ch === '"') {
      // Quoted cell: up to the closing quote not followed by another.
      let j = i + 1;
      let out = "";
      for (; j < s.length; j++) {
        if (s[j] === '"') {
          if (s[j + 1] === '"') {
            out += '"';
            j++;
          } else break;
        } else out += s[j];
      }
      const next = s[j + 1];
      if (j < s.length && (next === undefined || next === "\t" || next === "\n")) {
        cell = out;
        i = j + 1;
        atStart = false;
        continue;
      }
    }
    atStart = false;
    if (ch === "\t") {
      row.push(cell);
      cell = "";
      atStart = true;
    } else if (ch === "\n") {
      row.push(cell);
      rows.push(row);
      row = [];
      cell = "";
      atStart = true;
    } else cell += ch;
    i++;
  }
  if (cell !== "" || row.length) {
    row.push(cell);
    rows.push(row);
  }
  return rows;
}

/** `shown`: keep the cells' text as written (Word's table paste), not as typing into a cell reads it. */
export function blockFromTsv(text: string, locale: string, shown = false): PasteBlock | null {
  const rows = parseTsv(text);
  if (!rows.length) return null;
  const cols = Math.max(...rows.map((r) => r.length));
  const cells = rows.map((r) => Array.from({ length: cols }, (_, c) => ({ value: shown ? (r[c] ?? "") : inputOfText(r[c] ?? "", locale) })));
  return { rows: rows.length, cols, cells, merges: [], styled: false };
}

// ─── HTML styles ───

const NAMED: Record<string, string> = {
  black: "000000",
  white: "FFFFFF",
  red: "FF0000",
  green: "008000",
  blue: "0000FF",
  yellow: "FFFF00",
  gray: "808080",
  grey: "808080",
  silver: "C0C0C0",
  maroon: "800000",
  navy: "000080",
  purple: "800080",
  orange: "FFA500",
  windowtext: "000000",
};

/** `#rgb`, `#rrggbb`, `rgb(r,g,b)` or a few names as `RRGGBB`; null for none/transparent. */
export function cssColor(v: string | undefined): string | null {
  if (!v) return null;
  const s = v.trim().toLowerCase();
  if (NAMED[s]) return NAMED[s];
  let m = /^#([0-9a-f]{6})$/.exec(s);
  if (m) return m[1].toUpperCase();
  m = /^#([0-9a-f])([0-9a-f])([0-9a-f])$/.exec(s);
  if (m) return (m[1] + m[1] + m[2] + m[2] + m[3] + m[3]).toUpperCase();
  m = /^rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*(?:,\s*([\d.]+)\s*)?\)$/.exec(s);
  if (m && (m[4] === undefined || parseFloat(m[4]) > 0)) return [m[1], m[2], m[3]].map((x) => Math.min(255, +x).toString(16).padStart(2, "0")).join("").toUpperCase();
  return null;
}

/** `prop: value; …` (CSS declarations) into a map; later wins. */
function declarations(css: string, into: Record<string, string> = {}): Record<string, string> {
  for (const part of css.split(";")) {
    const i = part.indexOf(":");
    if (i < 0) continue;
    const k = part.slice(0, i).trim().toLowerCase();
    if (k) into[k] = part.slice(i + 1).trim();
  }
  return into;
}

/** Class and element rules of the document's `<style>` blocks (`.xl65 {…}`, `td {…}`). */
function styleRules(doc: Document): Map<string, string> {
  const rules = new Map<string, string>();
  for (const el of Array.from(doc.querySelectorAll("style"))) {
    const css = (el.textContent ?? "").replace(/<!--|-->/g, "").replace(/\/\*[\s\S]*?\*\//g, "");
    for (const m of css.matchAll(/([^{}]+)\{([^}]*)\}/g)) {
      for (const sel of m[1].split(",")) rules.set(sel.trim().toLowerCase(), (rules.get(sel.trim().toLowerCase()) ?? "") + ";" + m[2]);
    }
  }
  return rules;
}

/** Excel's `mso-number-format` value as a format code (`"\#\,\#\#0\.00"` → `#,##0.00`). */
export function msoNumberFormat(v: string, locale: string): string | null {
  let s = v.trim();
  if (s.startsWith('"') && s.endsWith('"')) s = s.slice(1, -1);
  s = s.replace(/\\(.)/g, "$1");
  const named: Record<string, string> = {
    general: "General",
    "short date": DAY_FIRST.test(locale) ? "dd/mm/yyyy" : "m/d/yyyy",
    "medium date": "dd-mmm-yy",
    "long date": "dddd, mmmm dd, yyyy",
    "short time": "h:mm",
    "medium time": "h:mm AM/PM",
    "long time": "h:mm:ss AM/PM",
    percent: "0.00%",
    fixed: "0.00",
    standard: "#,##0.00",
    scientific: "0.00E+00",
  };
  const n = named[s.toLowerCase()];
  if (n) return n === "General" ? null : n;
  return s || null;
}

function borderLine(v: string | undefined): PasteBorderLine | undefined | null {
  if (v === undefined) return undefined;
  const s = v.trim().toLowerCase();
  if (!s || /\bnone\b|\bhidden\b/.test(s) || /^0(px|pt)?\b/.test(s)) return null;
  const width = /([\d.]+)(px|pt)/.exec(s);
  const px = width ? parseFloat(width[1]) * (width[2] === "pt" ? 4 / 3 : 1) : 1;
  let style = px <= 1.4 ? "thin" : px <= 2.5 ? "medium" : "thick";
  if (/\bdashed\b/.test(s)) style = px <= 1.4 ? "dashed" : "mediumDashed";
  else if (/\bdotted\b/.test(s)) style = "dotted";
  else if (/\bdouble\b/.test(s)) style = "double";
  const color = s
    .split(/\s+/)
    .map((t) => (/^(windowtext|black|auto)$/.test(t) ? null : cssColor(t)))
    .find((c) => c);
  return color ? { style, color } : { style };
}

const GENERIC_FONTS = new Set(["sans-serif", "serif", "monospace", "cursive", "fantasy", "system-ui", "arial unicode ms"]);

/** A cell's declarations (rules for `td`, its classes, its own `style`) as a pasted format. */
function styleOf(d: Record<string, string>, td: Element, locale: string): PasteStyle {
  const st: PasteStyle = {};
  const weight = d["font-weight"];
  if (weight && (/bold/.test(weight) || parseInt(weight, 10) >= 600)) st.bold = true;
  if (/italic|oblique/.test(d["font-style"] ?? "")) st.italic = true;
  if (/underline/.test(d["text-decoration"] ?? d["text-decoration-line"] ?? "") || /single|double/.test(d["text-underline-style"] ?? "")) st.underline = true;
  if (td.querySelector("b, strong")) st.bold = true;
  if (td.querySelector("i, em")) st.italic = true;
  if (td.querySelector("u")) st.underline = true;
  const color = cssColor(d.color) ?? cssColor(td.querySelector("font[color]")?.getAttribute("color") ?? undefined);
  if (color && color !== "000000") st.font_color = color;
  const bg = cssColor(d["background-color"] ?? d.background?.split(/\s+/)[0] ?? td.getAttribute("bgcolor") ?? undefined);
  // White is the sheet itself; a white fill would only hide the grid lines.
  if (bg && bg !== "FFFFFF") st.fill = bg;
  const size = /([\d.]+)\s*(pt|px)/.exec(d["font-size"] ?? "");
  if (size) st.size = Math.round(parseFloat(size[1]) * (size[2] === "px" ? 0.75 : 1) * 2) / 2;
  const family = (d["font-family"] ?? "")
    .split(",")
    .map((f) => f.trim().replace(/^["']|["']$/g, ""))
    .find((f) => f && !GENERIC_FONTS.has(f.toLowerCase()));
  if (family && family.length <= 31) st.font = family;
  const align = (d["text-align"] ?? td.getAttribute("align") ?? "").toLowerCase();
  if (["left", "center", "right", "justify"].includes(align)) st.align = align;
  const valign = (d["vertical-align"] ?? td.getAttribute("valign") ?? "").toLowerCase();
  if (valign === "top" || valign === "bottom") st.valign = valign;
  else if (valign === "middle" || valign === "center") st.valign = "center";
  if (/^(normal|pre-wrap|pre-line)$/.test((d["white-space"] ?? "").toLowerCase()) || /break-word/.test(d["word-wrap"] ?? d["overflow-wrap"] ?? "")) st.wrap = true;
  const fmt = d["mso-number-format"] ? msoNumberFormat(d["mso-number-format"], locale) : sheetsNumberFormat(td);
  if (fmt) st.num_format = fmt;
  const all = d.border;
  const sides = { top: borderLine(d["border-top"] ?? all), right: borderLine(d["border-right"] ?? all), bottom: borderLine(d["border-bottom"] ?? all), left: borderLine(d["border-left"] ?? all) };
  if (Object.values(sides).some((l) => l)) {
    st.border = {};
    for (const [k, l] of Object.entries(sides)) if (l) st.border[k as keyof typeof sides] = l;
  }
  return st;
}

function sheetsNumberFormat(td: Element): string | null {
  const raw = td.getAttribute("data-sheets-numberformat");
  if (!raw) return null;
  try {
    const f = (JSON.parse(raw) as Record<string, unknown>)["2"];
    return typeof f === "string" && f && f !== "General" ? f : null;
  } catch {
    return null;
  }
}

/** The cell's shown text: whitespace collapsed like a browser, `<br>` as a line break. */
function textOf(td: Element): string {
  const clone = td.cloneNode(true) as Element;
  for (const br of Array.from(clone.querySelectorAll("br"))) br.replaceWith("\u0000");
  for (const s of Array.from(clone.querySelectorAll("style, script"))) s.remove();
  return (clone.textContent ?? "")
    .replace(/ /g, " ")
    .replace(/[ \t\r\n]+/g, " ")
    .replace(/ ?\u0000 ?/g, "\n")
    .trim();
}

const numberCell = (text: string): PasteBlockCell => ({ value: text, raw: Number(text) });

function valueOf(td: Element, locale: string, shown = false): PasteBlockCell {
  if (shown) return { value: textOf(td) };
  const num = td.getAttribute("x:num");
  if (num !== null && num.trim() !== "" && Number.isFinite(Number(num))) return numberCell(num.trim());
  const sheets = td.getAttribute("data-sheets-value");
  if (sheets) {
    try {
      const v = JSON.parse(sheets) as Record<string, unknown>;
      if (v["1"] === 3 && typeof v["3"] === "number") return numberCell(String(v["3"]));
      if (v["1"] === 4) return { value: v["4"] ? "TRUE" : "FALSE" };
      // Text in Sheets stays text, also when it reads like a number or a date.
      if (v["1"] === 2 && typeof v["2"] === "string") return { value: /^[=']|^[-+\d.,/: %]+$/.test(v["2"]) ? `'${v["2"]}` : v["2"] };
    } catch {
      // not JSON: the shown text
    }
  }
  const text = textOf(td);
  if (num !== null) {
    const n = localeNumber(text, locale) ?? text.replace(/\s/g, "");
    if (Number.isFinite(Number(n))) return n ? numberCell(n) : { value: n };
  }
  return { value: inputOfText(text, locale) };
}

/** A CSS or attribute width (`48pt`, `64px`, `64`) in px; null when it is not one. */
function pxOf(v: string | null | undefined): number | null {
  const m = /^\s*([\d.]+)\s*(px|pt)?\s*$/i.exec(v ?? "");
  if (!m) return null;
  const n = parseFloat(m[1]) * (m[2]?.toLowerCase() === "pt" ? 4 / 3 : 1);
  return n > 0 ? n : null;
}

/** The widths of the table's `cols` columns from `<col>` (with `span`), else from the first row's cells; null unless every column has one. */
function columnWidths(table: Element, trs: Element[], cols: number): number[] | null {
  const widthOf = (e: Element) => pxOf(/(?:^|;)\s*width\s*:\s*([^;]+)/i.exec(e.getAttribute("style") ?? "")?.[1]) ?? pxOf(e.getAttribute("width"));
  const out: number[] = [];
  for (const col of Array.from(table.querySelectorAll("col")).filter((c) => c.closest("table") === table)) {
    const w = widthOf(col);
    const span = Math.max(1, parseInt(col.getAttribute("span") ?? "1", 10) || 1);
    for (let i = 0; i < span; i++) out.push(w ?? 0);
  }
  if (out.length < cols && trs[0]) {
    out.length = 0;
    for (const td of Array.from(trs[0].children).filter((e) => /^(td|th)$/i.test(e.tagName))) {
      const span = Math.max(1, parseInt(td.getAttribute("colspan") ?? "1", 10) || 1);
      const w = widthOf(td);
      for (let i = 0; i < span; i++) out.push(w && span ? w / span : 0);
    }
  }
  return out.length >= cols && out.slice(0, cols).every((w) => w > 0) ? out.slice(0, cols) : null;
}

/** The first table of a clipboard `text/html` as a block; null when it has none. */
export function blockFromHtml(html: string, locale: string, shown = false): PasteBlock | null {
  const doc = new DOMParser().parseFromString(html, "text/html");
  const table = doc.querySelector("table");
  if (!table) return null;
  const rules = styleRules(doc);
  const base = rules.get("td") ?? "";
  const grid: Array<Array<PasteBlockCell | null | undefined>> = [];
  const merges: SpreadsheetArea[] = [];
  const trs = Array.from(table.querySelectorAll("tr")).filter((tr) => tr.closest("table") === table);
  trs.forEach((tr, r) => {
    grid[r] ??= [];
    let c = 0;
    for (const td of Array.from(tr.children).filter((e) => /^(td|th)$/i.test(e.tagName))) {
      while (grid[r][c] !== undefined) c++;
      const colspan = Math.max(1, Math.min(16384, parseInt(td.getAttribute("colspan") ?? "1", 10) || 1));
      const rowspan = Math.max(1, Math.min(trs.length - r, parseInt(td.getAttribute("rowspan") ?? "1", 10) || 1));
      const d = declarations(base);
      for (const cls of Array.from(td.classList)) declarations(rules.get(`.${cls.toLowerCase()}`) ?? rules.get(`td.${cls.toLowerCase()}`) ?? "", d);
      declarations(td.getAttribute("style") ?? "", d);
      // Inline styles on a single wrapping span/font (Numbers and similar) count as the cell's.
      const only = td.children.length === 1 ? td.children[0] : null;
      if (only && /^(span|font|p|div)$/i.test(only.tagName)) declarations(only.getAttribute("style") ?? "", d);
      grid[r][c] = { ...valueOf(td, locale, shown), style: styleOf(d, td, locale) };
      for (let dr = 0; dr < rowspan; dr++) {
        grid[r + dr] ??= [];
        for (let dc = 0; dc < colspan; dc++) if (dr || dc) grid[r + dr][c + dc] = null;
      }
      if (colspan > 1 || rowspan > 1) merges.push({ firstRow: r, firstCol: c, lastRow: r + rowspan - 1, lastCol: c + colspan - 1 });
      c += colspan;
    }
  });
  const rows = grid.length;
  const cols = Math.max(0, ...grid.map((r) => r.length));
  if (!rows || !cols) return null;
  const cells = grid.map((r) => Array.from({ length: cols }, (_, c) => (r[c] === undefined ? { value: "" } : r[c]!)));
  // A merged area's other cells are written empty (cleared) with the area's format.
  for (const m of merges) {
    const top = cells[m.firstRow][m.firstCol];
    for (let r = m.firstRow; r <= m.lastRow; r++) for (let c = m.firstCol; c <= m.lastCol; c++) if (r !== m.firstRow || c !== m.firstCol) cells[r][c] = { value: "", style: top?.style };
  }
  const colWidths = columnWidths(table, trs, cols);
  return { rows, cols, cells, merges, styled: true, ...(colWidths ? { colWidths } : {}) };
}

/** The block a clipboard holds: HTML when it has a table, else TSV text. */
export function blockFromClipboard(html: string | null | undefined, text: string | null | undefined, locale: string, shown = false): PasteBlock | null {
  if (html) {
    const b = blockFromHtml(html, locale, shown);
    if (b) return b;
  }
  return text ? blockFromTsv(text, locale, shown) : null;
}
