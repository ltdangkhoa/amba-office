/**
 * Copying cells of a Word table: a selection that spans several cells of one table goes to
 * the clipboard as Word puts it, tab-separated text (a tab between cells, a line break between
 * rows; a cell's own tabs, line breaks and blanks stay as they are) and an HTML `<table>` with each cell's text, bold and italic. A sheet or a Word table
 * then takes it as a rows x columns block (`wordPasteTable.ts` reads the same shapes). A selection
 * inside one cell, or one that reaches outside the table, stays plain text.
 */
import type { DocxTableCell, DocxTableMap, DocxFragmentInfo, DocxPageLayout } from "./types";
import { cellOfParagraph, tableTarget } from "./tableTarget";
import { lineParagraph, withoutObjects, type PageText } from "./pageText";
import { paragraphTexts, type ParagraphText } from "./wordDoc";

export interface TableClip {
  text: string;
  html: string;
}

const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
/** Blanks that HTML would take for one, or for none. */
const BLANKS = /^[ \u00a0]|[ \u00a0]$|\t|\u00a0| {2}| \n|\n /;

/** The text of a paragraph as its pieces on the pages have it: nothing in the place of what they do not. */
function textOfParagraph(p: ParagraphText | undefined): string {
  let [out, at] = ["", 0];
  for (const f of [...(p?.frags ?? [])].sort((a, b) => a.start - b.start)) {
    const chars = Array.from(f.text);
    out += chars.slice(Math.max(0, at - f.start)).join("");
    at = Math.max(at, f.start + chars.length);
  }
  return withoutObjects(out);
}

/** What a CSS font string (`italic bold 12px Arial`) says about the style. */
function styleOf(font: string | undefined): { bold: boolean; italic: boolean } {
  const f = font ?? "";
  return { bold: /\b(bold|[6-9]00)\b/.test(f), italic: /\b(italic|oblique)\b/.test(f) };
}

export interface TableCopyInput {
  tables: DocxTableMap[] | undefined;
  layout: DocxPageLayout;
  /** The paragraphs of the selection's two ends. */
  ends: [number, number];
  textOf: (page: number) => PageText | null;
  fragmentsOf: (page: number) => DocxFragmentInfo[];
}

/** The clipboard text of the cells a selection spans; null when it is not a selection across cells of one table. */
export function tableClip(i: TableCopyInput): TableClip | null {
  const a = cellOfParagraph(i.tables, i.ends[0]);
  const b = cellOfParagraph(i.tables, i.ends[1]);
  if (!a || !b || a.table !== b.table || a.cell === b.cell) return null;
  const target = tableTarget(i.tables, i.ends[0], i.ends[1]);
  if (!target) return null;
  const map = i.tables![a.table];
  const { row, col, rows, cols } = target.rect;
  const texts = paragraphTexts(i.layout);

  const cellText = (c: DocxTableCell) => {
    const parts: string[] = [];
    for (let p = c.first; p <= c.last; p++) parts.push(textOfParagraph(texts.get(p)));
    return parts.join("\n");
  };
  /** A cell is bold / italic when every painted line of its paragraphs is. */
  const styled = (c: DocxTableCell) => {
    let bold = true;
    let italic = true;
    let seen = false;
    const pages = new Set<number>();
    for (let p = c.first; p <= c.last; p++) texts.get(p)?.frags.forEach((f) => pages.add(f.page));
    for (const page of pages) {
      const pt = i.textOf(page);
      const frags = i.fragmentsOf(page);
      for (const line of pt?.lines ?? []) {
        const para = lineParagraph(line, frags);
        if (para === null || para < c.first || para > c.last || !line.text.trim()) continue;
        const s = styleOf(line.font);
        bold &&= s.bold;
        italic &&= s.italic;
        seen = true;
      }
    }
    return { bold: seen && bold, italic: seen && italic };
  };

  const grid: string[][] = Array.from({ length: rows }, () => Array<string>(cols).fill(""));
  const htmlRows: string[] = Array.from({ length: rows }, () => "");
  for (const c of [...map.cells].sort((x, y) => x.row - y.row || x.col - y.col)) {
    if (c.vMerge === 2 || c.row < row || c.row >= row + rows || c.col < col || c.col >= col + cols) continue;
    const text = cellText(c);
    grid[c.row - row][c.col - col] = text;
    const st = styled(c);
    let inner = esc(text).replace(/\n/g, "<br>");
    if (st.bold) inner = `<b>${inner}</b>`;
    if (st.italic) inner = `<i>${inner}</i>`;
    let rowSpan = 1;
    if (c.vMerge === 1) while (map.cells.some((x) => x.vMerge === 2 && x.col === c.col && x.row === c.row + rowSpan)) rowSpan++;
    const span = `${c.colSpan > 1 ? ` colspan="${c.colSpan}"` : ""}${rowSpan > 1 ? ` rowspan="${rowSpan}"` : ""}`;
    const keeps = BLANKS.test(text) ? ' style="white-space:pre"' : "";
    htmlRows[c.row - row] += `<td${span}${keeps}>${inner}</td>`;
  }
  return {
    text: grid.map((r) => r.join("\t")).join("\n"),
    html: `<table>${htmlRows.map((r) => `<tr>${r}</tr>`).join("")}</table>`,
  };
}

/** Writes both flavours to the system clipboard (false when it refuses). */
export async function writeTableClip(clip: TableClip): Promise<boolean> {
  try {
    const blob = (type: string, body: string) => new Blob([body], { type });
    await navigator.clipboard.write([new ClipboardItem({ "text/plain": blob("text/plain", clip.text), "text/html": blob("text/html", clip.html) })]);
    return true;
  } catch {
    try {
      await navigator.clipboard.writeText(clip.text);
      return true;
    } catch {
      return false;
    }
  }
}
