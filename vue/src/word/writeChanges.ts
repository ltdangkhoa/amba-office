/**
 * What the writes that move whole paragraphs do to them, for the trail (`ownTrail`): told by the pages
 * they were asked for on (`l`) and by what the file answers, with the rules of the file's own edits. A
 * number that only the new pages have stays open (`became: null`); a write that says neither is null.
 */
import type { DocxPageLayout, DocxRange, DocxReplaceParagraph, DocxParaTarget, DocxNewTable, DocxPastedTable, DocxTableCell, DocxTableEdit } from "./types";
import type { Came, OwnChange, OwnChanges } from "./ownTrail";
import { OBJECT_CHAR } from "./pageText";
import { addressOf } from "./storyTarget";
import { allTables } from "./tableTarget";
import { cpLength, cpSlice } from "./typingModel";
import { paragraphTexts } from "./wordDoc";
import type { WordImageEdit, WordSelectionEnd } from "./wordEditStep";

type Layout = DocxPageLayout | null;

const put = (paragraph: number, became: number | null): OwnChange => ({ kind: "block", paragraph, count: 0, became });
const taken = (paragraph: number, count: number, became: number | null = 0): OwnChange => ({ kind: "block", paragraph, count, became });
/** Paragraphs `from..to` are others now, which came of them. */
const redone = (from: number, to: number, became: number | null = null): OwnChange => ({ kind: "block", paragraph: from, count: to - from + 1, became, kept: true });
/** The same, each told by the one it came of; the write began at the `began`th. */
const told = (paragraph: number, count: number, from: Came[], began = 0): OwnChange => ({ kind: "block", paragraph, count, became: from.length, kept: true, from, began });
/** The text of `paragraph` changed, how is not told. */
export const reworded = (paragraph: number): OwnChange => redone(paragraph, paragraph, 1);

/** What removing `range` does to the paragraphs, the text then `text`. */
export const removedRange = (r: DocxRange, text: string): OwnChange => ({ kind: "lines", paragraph: r.from, last: r.to, count: 1, first: text, end: text, head: r.fromOffset, tail: cpLength(r.toText) - r.toOffset, was: { first: r.fromText, end: r.toText } });

/** `became` paragraphs put in at `offset` of `paragraph` (its text `text`), which they split; `end`: at its
 * end, where none is split off and one more may come after them. */
function putAt(paragraph: number, text: string, offset: number, became: number | null, end: "splits" | "after"): OwnChange[] {
  if (offset === 0) return [put(paragraph, became)];
  if (end === "after" && offset >= cpLength(text)) return [put(paragraph + 1, null)];
  return [{ kind: "split", paragraph, first: cpSlice(text, 0, offset), second: cpSlice(text, offset) }, put(paragraph + 1, became)];
}

/** A page break at `offset`: a paragraph of its own. */
export const pageBreakPut = (paragraph: number, text: string, offset: number) => putAt(paragraph, text, offset, 1, "splits");
/** A table of contents at `offset`. */
export const tocPut = (paragraph: number, text: string, offset: number) => putAt(paragraph, text, offset, null, "splits");

/** A new table at `offset`, over the selection up to `to`; `caret`: its first cell's paragraph. */
export function tablePut(paragraph: number, expected: string, offset: number, table: DocxNewTable, to: WordSelectionEnd | undefined, caret: number): OwnChange[] {
  const text = to ? cpSlice(expected, 0, offset) + cpSlice(to.expected, to.offset) : expected;
  const gone: OwnChange[] = !to
    ? []
    : to.paragraph === paragraph
      ? [{ kind: "text", paragraph, text, was: expected }]
      : [removedRange({ from: paragraph, fromText: expected, fromOffset: offset, to: to.paragraph, toText: to.expected, toOffset: to.offset }, text)];
  const cells = "rows" in table ? table.rows * table.cols : null;
  // Before the paragraph a blank keeps it from a table above, and the caret is behind that one.
  const at = text ? offset : 0;
  return [...gone, ...putAt(paragraph, text, at, cells === null ? null : cells + (at ? 0 : caret - paragraph), "after")];
}

/** A picture put in, resized or removed. */
export function pictureChange(edit: WordImageEdit): OwnChanges {
  const { op, paragraph, expected } = edit;
  if (op === "resize") return [];
  if (op === "insert") return expected ? putAt(paragraph, expected, edit.offset, 1, "after") : [{ kind: "text", paragraph, text: OBJECT_CHAR, was: "" }, put(paragraph + 1, null)];
  const only = expected.split(OBJECT_CHAR).length === 2;
  return only ? { kind: "text", paragraph, text: expected.replace(OBJECT_CHAR, ""), was: expected } : reworded(paragraph);
}

/** The paragraphs of cell `c`, counted from `from`. */
const own = (c: DocxTableCell, from: number): Came[] => Array.from({ length: c.last - c.first + 1 }, (_, i) => ({ at: c.first + i - from }));

/** An edit of a table, its cells in `l`. */
export function tableChange(l: Layout, edit: DocxTableEdit, target?: DocxParaTarget): OwnChanges {
  const part = target?.kind === "part" ? target.part : undefined;
  const map = allTables(l)?.find((m, i) => m.part === part && (m.index ?? i) === edit.table);
  if (!map?.cells.length) return null;
  const cells = [...map.cells].sort((a, b) => a.row - b.row || a.col - b.col);
  const rows = cells[cells.length - 1].row + 1;
  const row = (r: number) => cells.filter((c) => c.row === r);
  const end = (c: DocxTableCell) => c.last + 1;
  const last = end(cells[cells.length - 1]);
  const start = (r: number) => row(r)[0]?.first ?? last;
  const size = (c: DocxTableCell) => end(c) - c.first;
  /** The rest of the merged cell `c`, in the rows below it. */
  const below = (c: DocxTableCell) => {
    const out: DocxTableCell[] = [];
    if (!c.vMerge) return out;
    for (let r = c.row + 1, next; (next = row(r).find((x) => x.vMerge === 2 && x.col === c.col && x.colSpan === c.colSpan)); r++) out.push(next);
    return out;
  };
  // From the last row up: what is done to one does not move those above it.
  const upward = (one: (r: DocxTableCell[]) => OwnChange[]) => Array.from({ length: rows }, (_, i) => one(row(rows - 1 - i))).flat();
  switch (edit.kind) {
    case "insertRows":
      return put(start(edit.side === "below" ? edit.at + 1 : edit.at), edit.count * row(edit.at).length);
    case "deleteRows": {
      const [from, to] = [start(edit.at), start(edit.at + edit.count)];
      // A merged cell that goes on below hands its paragraphs down, for those of the cell there.
      const next = edit.at + edit.count;
      const goes = cells.filter((c) => c.vMerge === 1 && c.row >= edit.at && c.row < next);
      const giver = (c: DocxTableCell) => goes.find((g) => below(g).includes(c));
      if (!row(next).some(giver)) return taken(from, to - from);
      return told(from, start(next + 1) - from, row(next).flatMap((c) => own(giver(c) ?? c, from)));
    }
    case "insertColumns": {
      const at = edit.side === "right" ? edit.at + 1 : edit.at;
      return upward((r) => {
        if (!r.length || r.some((c) => c.col < at && at < c.col + c.colSpan)) return [];
        const next = r.find((c) => c.col >= at);
        return [put(next ? next.first : end(r[r.length - 1]), edit.count)];
      });
    }
    case "deleteColumns":
      return upward((r) => r.filter((c) => c.col >= edit.at && c.col + c.colSpan <= edit.at + edit.count).reverse().map((c) => taken(c.first, size(c))));
    case "mergeCells": {
      const { rect } = edit;
      const inside = cells.filter((c) => c.row >= rect.row && c.row < rect.row + rect.rows && c.col >= rect.col && c.col < rect.col + rect.cols);
      if (!inside.length) return null;
      const [first, ...others] = inside.filter((c) => c.vMerge !== 2);
      const from = inside[0].first;
      const to = inside[inside.length - 1].last;
      // The first cell takes the others' paragraphs that hold something, and keeps its own unless none does. What
      // the pages do not tell of (a formula, a floating picture) makes their number another: then no place is told.
      const holds = (p: number) =>
        !!paragraphTexts(l!).get(p)?.text ||
        !!l!.revisions?.some((r) => (r.kind === "delete" || r.kind === "moveFrom") && r.paragraph <= p && p <= r.lastParagraph) ||
        !!l!.comments?.some((c) => c.end?.[0] === p);
      const says = (c: Came) => holds(from + c!.at);
      const more = others.flatMap((c) => own(c, from)).filter(says);
      const mine = own(first ?? inside[0], from);
      const all = more.length && !mine.some(says) ? more : [...mine, ...more];
      // The merged cell has a blank paragraph in each row below.
      const became = (c: DocxTableCell): Came[] => (!inside.includes(c) ? own(c, from) : c === inside[0] ? all : inside.find((x) => x.row === c.row) === c ? [null] : []);
      return told(from, to - from + 1, cells.filter((c) => c.first >= from && c.last <= to).flatMap(became));
    }
    case "splitCell": {
      const cell = row(edit.row).find((c) => c.col <= edit.col && edit.col < c.col + c.colSpan);
      if (!cell) return null;
      const top = cell.vMerge === 2 ? cells.find((c) => c.vMerge === 1 && below(c).includes(cell)) : cell;
      if (!top) return null;
      const beside = (c: DocxTableCell) => (c.colSpan > 1 ? [put(end(c), c.colSpan - 1)] : []);
      // Each lower part is a cell of its own again, with one blank paragraph.
      const lower = (c: DocxTableCell) => [...beside(c), ...(size(c) > 1 ? [taken(c.first + 1, size(c) - 1)] : [])];
      return [...below(top).reverse().flatMap(lower), ...beside(top)];
    }
    case "deleteTable":
      return taken(cells[0].first, last - cells[0].first, null);
    case "setCellShading":
    case "setCellBorders":
    case "setColumnWidth":
    case "setRowHeight":
    case "setHeaderRows":
      return [];
    default:
      return null;
  }
}

/** The column each cell of `rows` starts in, as the file lays them out: a cell merged down keeps its columns in
 * the rows below, whose cells go to the right of it. */
function sourceColumns(rows: DocxPastedTable["rows"]): { col: number; text: string }[][] {
  const down: { col: number; span: number; left: number }[] = [];
  return rows.map((row) => {
    let at = 0;
    const carried = () => {
      const d = down.find((x) => x.col === at && x.left > 0);
      if (d) [d.left, at] = [d.left - 1, at + d.span];
      return !!d;
    };
    const reach = Math.max(0, ...down.filter((d) => d.left > 0).map((d) => d.col + d.span));
    const out = row.map(({ text, colSpan, rowSpan }) => {
      while (carried());
      const [col, span] = [at, colSpan || 1];
      if (rowSpan && rowSpan > 1) down.push({ col, span, left: rowSpan - 1 });
      at += span;
      return { col, text };
    });
    while (at < reach) if (!carried()) at++;
    return out;
  });
}

/** `pasted` filled into the cells from (`row`, `col`) on, rows added where the table ends. A line break starts
 * a paragraph; the lower part of a merged cell is left as it is. */
export function tableFilled(l: Layout, table: number, row: number, col: number, pasted: DocxPastedTable, target?: DocxParaTarget): OwnChanges {
  const part = target?.kind === "part" ? target.part : undefined;
  const cells = [...(allTables(l)?.find((m, i) => m.part === part && (m.index ?? i) === table)?.cells ?? [])].sort((a, b) => a.row - b.row || a.col - b.col);
  const rows = Math.max(-1, ...cells.map((c) => c.row)) + 1;
  const inside = cells.filter((c) => c.row >= row && c.row < row + pasted.rows.length);
  if (!inside.length) return null;
  const from = inside[0].first;
  const last = inside[inside.length - 1].last;
  const lands = sourceColumns(pasted.rows);
  let began: number | undefined;
  const cell = (c: DocxTableCell, source: { col: number; text: string }[], added: boolean): Came[] => {
    // The first source cell that lands on it.
    const text = added || c.vMerge !== 2 ? source.find((s) => c.col <= col + s.col && col + s.col < c.col + c.colSpan)?.text : undefined;
    if (text === undefined) return added ? [null] : own(c, from);
    const more = Array<null>(text.split(/\r\n|\r|\n/).length - 1).fill(null);
    if (added) return [null, ...more];
    began ??= c.first - from;
    return [{ at: c.first - from, reworded: true }, ...more];
  };
  const came = lands.flatMap((source, i) => cells.filter((c) => c.row === Math.min(row + i, rows - 1)).flatMap((c) => cell(c, source, row + i >= rows)));
  return told(from, last - from + 1, came, began);
}

/** Tracked changes `ids` taken or refused: text that goes changes its paragraph, a paragraph mark that goes
 * joins it with the next one, a row that goes takes its paragraphs out; else only the mark of the change goes. */
export function reviewed(l: Layout, action: "accept" | "reject", ids: string[] | "all"): OwnChanges {
  const all = l?.revisions?.filter((r) => ids === "all" || ids.includes(r.id));
  if (!all?.length || l!.truncated) return null;
  const goes = action === "accept" ? ["delete", "moveFrom", "paragraphDelete", "rowDelete"] : ["insert", "moveTo", "paragraphInsert", "rowInsert"];
  // The first and the last paragraph of each change; those that touch are one.
  const parts: { from: number; to: number; row: boolean; joined: number; marks: boolean }[] = [];
  for (const r of [...all].sort((a, b) => a.paragraph - b.paragraph || Number(b.kind.startsWith("row")) - Number(a.kind.startsWith("row")))) {
    const row = r.kind.startsWith("row");
    if (/format$/i.test(r.kind) || (!goes.includes(r.kind) && r.kind !== "insert" && r.kind !== "moveTo" && r.kind !== "delete" && r.kind !== "moveFrom")) continue;
    const joined = r.kind.startsWith("paragraph") ? 1 : 0;
    const to = row ? r.lastParagraph : r.paragraph + joined;
    const last = parts[parts.length - 1];
    if (last && r.paragraph <= last.to) {
      if (last.row) continue;
      if (row) return null;
      Object.assign(last, { to: Math.max(last.to, to), joined: last.joined + joined, marks: last.marks && !!joined });
    } else parts.push({ from: r.paragraph, to, row, joined, marks: !!joined });
  }
  return parts.reverse().map((p): OwnChange => {
    const count = p.to - p.from + 1;
    if (p.row) return taken(p.from, count);
    const became = count - p.joined;
    if (!p.marks || became !== 1) return redone(p.from, p.to, became);
    // Only paragraph marks go: one text behind the other.
    const texts = Array.from({ length: count }, (_, i) => paragraphTexts(l!).get(p.from + i)?.text ?? "");
    return { kind: "block", paragraph: p.from, count, became, kept: true, texts };
  });
}

/** Matches replaced by `text`; `all`: none of them was skipped. */
export function replacedText(l: Layout, paragraphs: DocxReplaceParagraph[], text: string, all: boolean, target?: DocxParaTarget): OwnChanges {
  const out: OwnChange[] = [];
  for (const p of paragraphs) {
    const id = target ? pageId(l, p.paragraph, target) : p.paragraph;
    if (id === null) return null;
    let [now, at] = ["", 0];
    for (const [a, b] of [...p.ranges].sort((x, y) => x[0] - y[0])) {
      now += cpSlice(p.expected, at, a) + text;
      at = b;
    }
    out.push(all ? { kind: "text", paragraph: id, text: now + cpSlice(p.expected, at), was: p.expected } : reworded(id));
  }
  return out;
}

/** The pages' number of paragraph `index` of the story `target`. */
function pageId(l: Layout, index: number, target: DocxParaTarget): number | null {
  if (!l?.stories || l.storyBase === undefined) return null;
  const { storyBase } = l;
  const i = l.stories.findIndex((_, k) => {
    const a = addressOf(l, storyBase + k);
    return a.paragraph === index && JSON.stringify(a.target) === JSON.stringify(target);
  });
  return i < 0 ? null : storyBase + i;
}
