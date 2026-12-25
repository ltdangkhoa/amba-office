/**
 * The typed text drawn over the painted pages until they are laid out again. Its lines are those the layout
 * answered for the newest text (`typedAnswers`). A letter never waits for an answer: until there is one, it is
 * put into the lines of the answer before, or of the page (`typedInto`), and nothing else moves. An Enter does:
 * the page stays as it is until its answer, or until the new pages where only they tell the caret's line (`typedEdge`).
 *
 * Per page: the changed lines on a white cover, the caret's bar, and how the painted page around them makes
 * room (`pageMoves`). A paragraph that goes over several pages or columns keeps its lines where the page has
 * them split; a line that no longer fits the last one is left to the new pages, and the caret on it stands at
 * the top of the next page. Paragraphs that a join or a removed selection took in are drawn as part of the
 * typed one where they stand right below it, else they are hidden and what is below them moves up.
 */
import { onScopeDispose, watch } from "vue";
import type { DocxFragmentInfo, DocxPageLayout, DocxPtRect } from "./types";
import { caretBox } from "./caretNav";
import { hideSteps, intersect, reflow, stackedBelow, type ReflowStep } from "./pageMoves";
import { offsetToCaret } from "./paraOffset";
import type { PageText } from "./pageText";
import { boxEnd, enterMayGoBack, unsureRows } from "./typedEdge";
import { typedAnswers, type TypedAnswer } from "./typedAnswers";
import { drawnFormat, spanOf } from "./typedFormat";
import { restingQuestion, typedQuestion, withComposition } from "./typedAsk";
import { drawnPage, typedLines, type DrawnPage, type TypedLine, type TypedOnPage } from "./typedPage";
import { barsOf, facesLoaded, movedRow, NEXT_PARAGRAPH, picturesOf, piecesOf, placeIn, rightOf, rowsFrom, rowsOfPage, sameRow, typedInto, type PagePart, type Row, type TypedBar, type TypedPiece, type TypedRows } from "./typedRows";
import { wrapTyped } from "./typedWrap";
import { movedOffset } from "./ownTrail";
import { storyAt } from "./storyTarget";
import { changedSpan } from "./textChange";
import { cpLength } from "./typingModel";
import type { Session, Shown, TypingCore } from "./typingSession";
import { cameFrom } from "./typingSure";
import { caretOfOffset } from "./useWordEditView";

/** The caret's bar, page points. */
export interface CaretBar {
  x: number;
  y: number;
  h: number;
}

export interface TypedPatch extends TypedOnPage {
  /** Painted white, page points; `holes`: pictures of the page that show through. */
  covers: { rect: DocxPtRect; holes: DocxPtRect[] }[];
  /** The text is drawn only inside this box, a table cell. */
  clip: DocxPtRect | null;
  /** What is drawn as one text each: a label, the pieces of a line. */
  texts: TypedPiece[][];
  bars: TypedBar[];
}

/** How long the caret rests in a paragraph before the layout is asked to get ready for it, ms. */
export const REST_MS = 150;
/** Paragraphs taken in at once whose lines are read; more are a removed selection, and those between its ends are only covered. */
const READ_BELOW = 4;

type Pending = Pick<TypingCore, "o" | "pending" | "blocked" | "beforeSplit" | "beforeJoin" | "shownAt">;

/** What the shown layout draws for the session: its paragraph there, text and caret, and how
 * many paragraphs below it are drawn as part of it (a pending join). */
export function shownAs(c: Pending, s: Session): Shown | null {
  const l = c.o.layout.value;
  if (!l) return null;
  const as = (paragraph: number, absorb = 0, before: string[] = []): Shown => ({
    paragraph,
    texts: [...before, s.text],
    text: [...before, s.text].join(NEXT_PARAGRAPH),
    caret: before.reduce((n, t) => n + cpLength(t) + 1, 0) + s.caret,
    absorb,
  });
  // Someone else's change moved it, or nobody can tell where it is: never over another paragraph.
  const at = c.shownAt(s);
  if (at !== s.paragraph) return at === null ? null : as(at);
  const { split, joining } = c.pending;
  const joined = joining && c.beforeJoin() ? joining : null;
  // An Enter in a paragraph a pending join made: the joined ones stay drawn as its part.
  if (split && s.origin === split && c.beforeSplit()) return as(split.paragraph, joined?.paragraph === split.paragraph ? joined.count : 0, partsBefore(s, split.head));
  if (joined && s.via === joined) return as(joined.paragraph, joined.count);
  return c.blocked.has(l.fileVersion) ? null : as(s.paragraph);
}

/** The paragraphs Enters split off before the one of `s`. `head` has them too, but not which "\n" is a line break of the text. */
function partsBefore(s: Session, head: string): string[] {
  const parts: string[] = [];
  for (let m = s.made; m; m = m.head ? m.prev : undefined) parts.unshift(m.part);
  if (parts.map((p) => `${p}\n`).join("") === head) return parts;
  return head ? head.slice(0, -1).split("\n") : [];
}

/** Lines in one box of the page. */
interface Slot {
  frag: DocxFragmentInfo;
  /** The boxes right below it whose text it has too. */
  absorb: DocxFragmentInfo[];
  painted: Row[];
  rows: Row[];
  /** What it gains in height. */
  growth: number;
  /** The rows from this one on may stand in another box: only the new pages tell. */
  doubt?: number;
}

interface Drawing {
  slots: Slot[];
  hidden: DocxFragmentInfo[];
  /** Between the ends of a removed selection, until the layout answers. */
  covered: DocxFragmentInfo[];
  /** The rows the page has of its own paragraph. */
  had: number;
  text: string;
  /** Of the page's text, for its pictures. */
  before: TypedRows;
  comp: [number, number] | null;
  caret: { slot: Slot; row: Row; x: number } | null;
  /** The page's body ends here for its last slot, whose rows from `y` on go to the next page. */
  over: { slot: Slot; from: Row } | null;
  /** Rows of which only the new pages tell where they stand (`unsureRows`): no caret is drawn there. */
  unsure: Set<Row>;
}

const bottomOf = (r: Row) => r.baseline + r.descent;
const topOf = (r: Row) => r.baseline - r.ascent;
const span = (base: string, text: string) => {
  const d = changedSpan(base, text, -1);
  return d.to - d.from + d.oldTo - d.from;
};

export function typedDraw(c: TypingCore) {
  const { o, ed } = c;
  const answers = typedAnswers({ host: () => o.port.host?.() ?? null, version: () => ed.baseVersion(), markup: () => !!o.layout.value?.markup, isStale: (e) => !!o.port.isStale?.(e) });

  /** Whether the text of `s` may be drawn: kept text whose paragraph is not in the pages as it was shows in the bar alone. */
  const drawable = (s: Session) => !s.held?.place || s.held.place.state === "same";

  /** The format waiting at the caret for typed text of `s`. */
  function waitingFor(s: Session, v: Shown) {
    const w = o.typedFormat?.();
    return w && w.len > 0 && (w.paragraph === s.paragraph || w.paragraph === v.paragraph) ? w : null;
  }

  /** The format an Enter took along, while the file does not have the two. */
  const enteredFor = (s: Session, v: Shown, composition: string) => drawnFormat(s, [...v.texts.slice(0, -1), withComposition(s.text, s.caret, composition)]);

  const compositionOf = (s: Session) => (s.owned ? c.composition.value : "");

  // ─── The questions ───

  const rootOf = (s: Session): object => {
    const from = cameFrom(s);
    return from ? rootOf(from) : s;
  };
  /** The page whose number a header shows. */
  const pageAt = (paragraph: number) => o.caretPosition()?.page ?? c.paraFrags(paragraph)[0]?.page ?? 0;
  const nameOf = (l: DocxPageLayout) => l.seen ?? l.fileVersion;
  const paintedAs = (l: DocxPageLayout, paragraph: number, absorb: number) => (ed.baseVersion() === l.fileVersion ? `${nameOf(l)} ${paragraph} ${absorb}` : undefined);

  function askTyped(s: Session, l: DocxPageLayout) {
    const v = drawable(s) ? c.shown(s) : null;
    if (!v) return answers.ask(null);
    const page = pageAt(v.paragraph);
    const composition = compositionOf(s);
    const q = typedQuestion(l, s, v, composition, waitingFor(s, v), page, enteredFor(s, v, composition));
    const first = s.paragraph - v.texts.length + 1;
    answers.ask(q, { root: rootOf(s), line: ed.line(), first, absorb: v.absorb, shown: nameOf(l), painted: paintedAs(l, v.paragraph, v.absorb), page: q?.ask.page });
  }

  /** Asks for what is typed, and once for the paragraph the caret rests in. Call it in an effect scope. */
  function asking() {
    let timer: ReturnType<typeof setTimeout> | null = null;
    const stop = () => {
      if (timer) clearTimeout(timer);
      timer = null;
    };
    // A write that landed may let a question be asked that was refused before it.
    watch([c.session, c.composition, o.layout, ed.saving, () => (c.session.value ? o.typedFormat?.() : null)], () => {
      const [s, l] = [c.session.value, o.layout.value];
      if (!s || !l) return answers.ask(null);
      stop();
      // The caret alone moved, or the pages have the text by now.
      if (!c.caughtUp(s)) askTyped(s, l);
    });
    watch(
      () => {
        const l = o.layout.value;
        if (c.session.value || !l || l.partial || !ed.canEdit.value || !ed.layoutCurrent()) return null;
        const p = o.caretPosition();
        return p?.paragraph == null || p.offset == null ? null : ([l, p.paragraph] as const);
      },
      (at) => {
        stop();
        if (!at || !o.port.host?.()?.typedLines) return;
        timer = setTimeout(() => {
          const [l, paragraph] = at;
          const text = c.layoutText(paragraph);
          if (l !== o.layout.value || c.session.value || text === null) return;
          const painted = paintedAs(l, paragraph, 0);
          if (painted === undefined || answers.heightOf(painted) !== undefined) return;
          const page = pageAt(paragraph);
          answers.ask(restingQuestion(l, paragraph, text, 0, page), { root: l, line: ed.line(), first: paragraph, absorb: 0, shown: nameOf(l), painted, page });
        }, REST_MS);
      },
    );
    onScopeDispose(stop);
  }

  // ─── The lines ───

  /** The parts of the page's lines that are of `frag`; null while its page is not read. */
  function partOf(frag: DocxFragmentInfo): PagePart | null {
    const pt = o.textOf(frag.page);
    const at = pt?.lines.find((l) => l.laid?.frag === frag)?.laid;
    const piece = at && pt?.lined?.page.pieces[at.piece];
    if (!piece) return null;
    return { lines: piece.lines, leftToRight: piece.links.map((k) => k.leftToRight), styles: pt!.lined!.page.styles, list: o.lists?.value.get(frag.page) ?? null };
  }

  /** The fragments drawn as one text with the one on `page`: a header and the first row of a table are on many pages, each whole. */
  function chainOn(paragraph: number, page: number): { frags: DocxFragmentInfo[]; repeated: boolean } | null {
    const all = c.paraFrags(paragraph);
    const chains: DocxFragmentInfo[][] = [];
    const length = cpLength(c.layoutText(paragraph) ?? "");
    for (const f of all) {
      const last = chains[chains.length - 1];
      const ended = last && last[last.length - 1].end >= length;
      if (!last || (f.start === 0 && ended && f.page !== last[last.length - 1].page)) chains.push([f]);
      else last.push(f);
    }
    if (chains.length <= 1) return chains.length ? { frags: chains[0], repeated: false } : null;
    const frags = chains.find((fs) => fs.some((f) => f.page === page));
    return frags ? { frags, repeated: true } : null;
  }

  let read: { key: unknown[]; rows: TypedRows } | null = null;
  const same = (a: unknown[] | undefined, b: unknown[]) => !!a && a.length === b.length && a.every((k, i) => k === b[i]);

  /** The lines the pages have of `groups`, the fragments of each paragraph. */
  function rowsRead(groups: DocxFragmentInfo[][]): TypedRows {
    const flat = groups.flat();
    const key = [groups.length, ...flat, ...new Set(flat.map((f) => o.textOf(f.page)))];
    if (!read || !same(read.key, key)) read = { key, rows: rowsOfPage(groups.map((fs) => fs.map((frag) => ({ frag, part: partOf(frag) })))) };
    return read.rows;
  }

  /** The last answer, where it still is about the text of `s`: its rows for the paragraphs drawn now. */
  function answered(s: Session, v: Shown, page: number): { of: TypedAnswer; rows: TypedRows; whole: boolean } | null {
    const a = answers.last.value;
    if (!a || a.root !== rootOf(s) || a.line !== ed.line() || (a.page !== undefined && a.page !== page)) return null;
    if (a.absorb !== v.absorb && v.absorb) return null;
    // Pages with the first ones of them were shown since.
    const n = s.paragraph - v.texts.length + 1 - a.first;
    if (n < 0 || n >= a.texts.length) return null;
    return { of: a, rows: rowsFrom(a.rows, n), whole: n === 0 };
  }

  function draw(s: Session, page: number): Drawing | null {
    const v = drawable(s) ? c.shown(s) : null;
    const chain = v && chainOn(v.paragraph, page);
    const l = o.layout.value;
    if (!v || !chain || !l) return null;
    const own = chain.frags;
    const below = Array.from({ length: v.absorb }, (_, i) => c.paraFrags(v.paragraph + 1 + i).filter((f) => !chain.repeated || f.page === page));
    const composition = compositionOf(s);
    const text = [...v.texts.slice(0, -1), withComposition(s.text, s.caret, composition)].join(NEXT_PARAGRAPH);
    const n = cpLength(composition);
    const [caret, comp] = [v.caret + n, n ? ([v.caret, v.caret + n] as [number, number]) : null];
    const w = waitingFor(s, v);
    const head = v.caret - s.caret;
    const typing = { align: own[0].align, waiting: w ? { from: head + w.at, to: head + w.at + w.len, change: w.change } : spanOf(enteredFor(s, v, composition), text) };

    const ends = below.length > READ_BELOW;
    const groups = [own, ...(ends ? below.slice(-1) : below)];
    const before = rowsRead(groups);
    const a = answered(s, v, page);
    // The later one of the two: an answer to a question about these pages, else the one that differs less from the text.
    if (a && (a.of.shown === nameOf(l) || span(a.rows.text, text) <= span(before.text, text))) {
      const last = own[own.length - 1];
      const stacked = stackedBelow(last, below.flat().filter((f) => f.page === last.page));
      const typed = typedInto(a.rows, text, caret, o.measure, typing);
      const { w: width } = own[0].rect;
      const wrapped = own.every((f) => f.rect.w === width) ? wrapTyped(typed, { base: a.rows, caret, width, align: own[0].align, indent: indentOf(own[0]), measure: o.measure }) : null;
      const grown = wrapped?.grown ?? 0;
      const slots = slotsOf(own, stacked, before, (wrapped?.rows ?? typed).rows, a.rows, groups.flat(), text);
      slots[slots.length - 1].growth += grown;
      const painted = `${nameOf(l)} ${v.paragraph} ${v.absorb}`;
      const height = answers.heightOf(painted);
      if (slots.length === 1 && a.whole && a.of.absorb === v.absorb && height !== undefined) slots[0].growth = a.of.lines.height - height + grown;
      const hidden = below.flat().filter((f) => !stacked.includes(f));
      const had = before.rows.filter((r) => r.home < own.length).length;
      const d = finish({ slots, hidden, covered: [], had, text, before, comp }, caret, true);
      if (v.texts.length < 2 || !d.caret || !d.unsure.has(d.caret.row)) return d;
    }
    // Enters alone.
    if (v.texts.length > 1 && !comp && v.texts.join("") === before.text) {
      const slots = own.map((frag, home): Slot => ({ frag, absorb: [], painted: before.rows.filter((r) => r.home === home), rows: before.rows.filter((r) => r.home === home), growth: 0 }));
      return finish({ slots, hidden: [], covered: [], had: 0, text: before.text, before, comp }, caret - v.texts.length + 1);
    }
    // What was typed into a paragraph before it was joined is put into it first.
    const j = s.joined;
    const joining = j?.from && !j.unsplit && v.absorb === 1 ? `${j.a}${NEXT_PARAGRAPH}${j.b}` : null;
    const from = joining === null ? before : typedInto(before, joining, -1, o.measure, typing);
    const { rows } = typedInto(from, text, caret, o.measure, typing);
    const slots = groups.flat().map((frag, home): Slot => ({ frag, absorb: [], painted: before.rows.filter((r) => r.home === home), rows: rows.filter((r) => r.home === home), growth: 0 }));
    return finish({ slots, hidden: [], covered: ends ? below.slice(0, -1).flat() : [], had: 0, text, before, comp }, caret);
  }

  /** Puts the rows of an answer into the boxes the paragraph has: each but the last keeps as many as fit it (`boxEnd`), or as the page has there where that is not known. `base`: them without what was typed since; `boxes`: what the rows of the page name (`home`). */
  function slotsOf(own: DocxFragmentInfo[], stacked: DocxFragmentInfo[], before: TypedRows, rows: Row[], base: TypedRows, boxes: DocxFragmentInfo[], text: string): Slot[] {
    const slots = own.map((frag, i): Slot => ({ frag, absorb: i === own.length - 1 ? stacked : [], painted: before.rows.filter((r) => r.home === i), rows: [], growth: 0 }));
    const had = slots.map((slot) => slot.painted.length);
    slots[slots.length - 1].painted.push(...before.rows.filter((r) => stacked.includes(boxes[r.home])));
    let k = 0;
    const endOf = (i: number) => {
      const slot = slots[k];
      const frag = slot.frag;
      const end = i < rows.length && k < slots.length - 1 ? bodyEnd(frag) : Infinity;
      // A break in the text ends it.
      if (end === Infinity || rows.some((r) => r.home !== rows[i].home) || !slot.painted.length) return null;
      const dy = slot.painted[0].top - rows[i].top;
      const from = rows.slice(i).map((r) => ({ ...r, top: r.top + dy, bottom: r.bottom + dy }));
      return boxEnd({ frag, painted: slot.painted, after: had.slice(k + 1).reduce((n, x) => n + x, 0), rows: from, text, end, loose: !!frag.cell || slots[k + 1].frag.page === frag.page, untold: storyAt(o.layout.value, frag.paragraph)?.kind === "endnote" });
    };
    let known = endOf(0);
    if (known) slots[0].doubt = known.doubt;
    rows.forEach((r, i) => {
      const cut = i > 0 && r.home !== rows[i - 1].home;
      if (k < slots.length - 1 && (cut || slots[k].rows.length >= (known?.keep ?? Math.max(1, slots[k].painted.length)))) {
        // What is not known of a box is not known of those after it.
        const lost = (slots[k].doubt ?? Infinity) < Infinity;
        k++;
        known = endOf(i);
        slots[k].doubt = lost ? 0 : known?.doubt;
      }
      slots[k].rows.push(r);
    });
    for (const slot of slots) {
      const [first, was] = [slot.rows[0], slot.painted[0]];
      const oldBottom = Math.max(...slot.painted.map((r) => r.bottom), slot.painted.length ? -Infinity : slot.frag.rect.y);
      if (!first) {
        slot.growth = (was?.top ?? slot.frag.rect.y) - oldBottom;
        continue;
      }
      const dy = (was?.top ?? slot.frag.rect.y) - first.top;
      slot.rows = slot.rows.map((r) => movedRow(r, slot.frag.rect.x, dy));
      // Rows a deletion took out leave their room until the next answer.
      const last = slot === slots[slots.length - 1] ? base.rows[base.rows.length - 1].bottom + dy : Math.max(...slot.rows.map((r) => r.bottom));
      slot.growth = last - oldBottom;
    }
    return slots;
  }

  /** Where the lines of the paragraph of `frag` start behind its first one, from its box; null: that is where the first one
   * starts, if at all. Undefined where the page is not told of indents: in notes and other stories. */
  function indentOf({ paragraph, tabs, rect }: DocxFragmentInfo): number | null | undefined {
    if (storyAt(o.layout.value, paragraph)) return undefined;
    return tabs?.hang === undefined ? null : tabs.hang - rect.x;
  }

  /** Where the body of the page of `frag` ends; not known in notes and other stories, which grow their own way. */
  function bodyEnd(frag: DocxFragmentInfo): number {
    const l = o.layout.value;
    const story = storyAt(l, frag.paragraph)?.kind;
    // 0: a layout made before pages carried it.
    return (story && story !== "endnote" ? 0 : l?.pages[frag.page]?.bodyBottom) || Infinity;
  }

  /** `d` with the caret at `at`; `answered`: and with the end of the page's body, in a layout that tells it. */
  function finish(d: Omit<Drawing, "caret" | "over" | "unsure">, at: number, answered = false): Drawing {
    const l = o.layout.value;
    const all = d.slots.flatMap((slot) => slot.rows.map((row) => ({ slot, row })));
    const place = placeIn(all.map((r) => r.row), at);
    const last = d.slots[d.slots.length - 1];
    if (!answered) return { ...d, caret: place && { ...all[place.row], x: place.x }, over: null, unsure: new Set() };
    const story = storyAt(l, last.frag.paragraph)?.kind;
    const end = bodyEnd(last.frag);
    const from = last.rows.find((r, i) => i > 0 && r.bottom > end + 0.5);
    const box = { frags: o.fragmentsOf(last.frag.page), stories: l?.storyBase ?? Number.MAX_SAFE_INTEGER, end, upward: story === "footnote" || story === "footer" || story === "textBox", untold: story === "endnote" };
    const unsure = new Set(unsureRows({ ...last, text: d.text, over: from }, box));
    for (const slot of d.slots) for (const r of slot.rows.slice(slot.doubt ?? Infinity)) unsure.add(r);
    const { frag } = d.slots[0];
    const rows = all.map((r) => r.row);
    if (enterMayGoBack({ frag, rows, text: d.text }, d.had, { ...box, frags: o.fragmentsOf(frag.page) }, roomBefore(frag))) for (const r of rows) unsure.add(r);
    return { ...d, caret: place && { ...all[place.row], x: place.x }, over: from ? { slot: last, from } : null, unsure };
  }

  /** The room left below the paragraph before the one of `frag` where that stands at the end of the page or column before; null: not known. */
  function roomBefore(frag: DocxFragmentInfo): number | null {
    const before = c.paraFrags(frag.paragraph - 1).slice(-1)[0];
    if (!before || before.cell || frag.cell || Math.abs(before.rect.w - frag.rect.w) > 0.5) return null;
    const beside = before.page === frag.page && before.rect.x + before.rect.w <= frag.rect.x;
    const end = bodyEnd(before);
    return (beside || before.page === frag.page - 1) && end < Infinity ? end - before.rect.y - before.rect.h : null;
  }

  /** The drawing of a page and what it was made of: a render asks for it more than once. */
  let kept: { key: unknown[]; pages: Map<number, { d: Drawing | null; patch?: TypedPatch | null }> } | null = null;
  function drawing(s: Session, page: number) {
    const v = c.shown(s);
    const w = v && waitingFor(s, v);
    const frags = v ? [v.paragraph, ...(v.absorb ? [v.paragraph + v.absorb] : [])].flatMap((p) => c.paraFrags(p)) : [];
    const key = [facesLoaded(), s, o.layout.value, answers.last.value, v?.paragraph, v?.text, v?.caret, v?.absorb, compositionOf(s), w?.at, w?.len, w?.change, v && enteredFor(s, v, "")?.change, s.held?.place, ed.line(), ...new Set(frags.map((f) => o.textOf(f.page)))];
    if (!kept || !same(kept.key, key)) kept = { key, pages: new Map() };
    let hit = kept.pages.get(page);
    if (!hit) kept.pages.set(page, (hit = { d: draw(s, page) }));
    return hit;
  }

  // ─── A page ───

  const fitting = (d: Drawing, slot: Slot) => (d.over?.slot === slot ? slot.rows.slice(0, slot.rows.indexOf(d.over.from)) : slot.rows);

  function patchOf(d: Drawing, page: number, pt: PageText): TypedPatch | null {
    const frags = o.fragmentsOf(page);
    const slots = d.slots.filter((slot) => slot.frag.page === page);
    const hidden = d.hidden.filter((f) => f.page === page);
    const covers: TypedPatch["covers"] = [];
    const [texts, bars, steps]: [TypedPiece[][], TypedBar[], ReflowStep[]] = [[], [], hidden.length ? hideSteps(pt, frags, hidden) : []];
    let clip: DocxPtRect | null = null;
    const pictures = d.slots.flatMap((slot) => slot.painted.flatMap(picturesOf));
    for (const slot of slots) {
      const { frag, painted } = slot;
      const rows = fitting(d, slot);
      const composed = (r: Row) => !!d.comp && placeIn([r], d.comp[0]) !== null;
      const unchanged = (r: Row | undefined, was: Row | undefined) => !!r && !!was && !composed(r) && sameRow(r, was);
      let a = 0;
      while (a < rows.length && unchanged(rows[a], painted[a])) a++;
      let [b, old] = [rows.length, painted.length];
      // Below the last changed one, too, the page's own lines stay.
      if (Math.abs(slot.growth) < 0.01) while (b > a && old > a && unchanged(rows[b - 1], painted[old - 1])) (b--, old--);
      const oldBottom = Math.max(frag.rect.y + frag.rect.h, ...slot.absorb.map((f) => f.rect.y + f.rect.h), ...painted.map((r) => r.bottom));
      const lastBottom = Math.max(...rows.map((r) => r.bottom), slot.painted[0]?.top ?? frag.rect.y);
      const flow = reflow(pt, frags, frag, slot.absorb, oldBottom, lastBottom, slot.growth);
      steps.push(...flow.steps);
      if (frag.cell) clip = { ...frag.cell, h: frag.cell.h + flow.growth };
      if (a >= b && a >= old && Math.abs(slot.growth) < 0.01) continue;
      const [mine, was] = [rows.slice(a, b), painted.slice(a, old)];
      for (const r of mine) {
        const own = piecesOf(r, d.comp, o.measure);
        const drawn = [...r.label.map((l) => [l]), ...(own.length ? [own] : [])];
        texts.push(...drawn.map((t) => t.map((p) => (o.measure.kerned?.(p.font, p.text) ? { ...p, kern: true } : p))));
        bars.push(...barsOf(r));
      }
      const both = [...mine, ...was];
      const left = Math.min(frag.rect.x, ...both.map((r) => Math.min(r.left, ...r.seen.slice(0, 1).map((l) => l.x), ...r.label.map((p) => p.x))));
      // A line that runs past the margin until the answer is there does not take the text beside it away.
      const right = Math.max(frag.rect.x + frag.rect.w, ...was.map(rightOf));
      const top = Math.min(...both.map((r) => Math.min(r.top, topOf(r))), both.length ? Infinity : oldBottom + slot.growth) - (a ? 0 : 1);
      const bottom = b < rows.length ? Math.max(...both.map((r) => r.bottom)) : Math.max(...mine.map((r) => Math.max(r.bottom, bottomOf(r))), oldBottom + slot.growth);
      const holes: DocxPtRect[] = [];
      for (const { at, rect } of mine.flatMap(picturesOf)) {
        const from = pictures.find((p) => p.at === movedOffset(d.text, d.before.text, at));
        if (!from) continue;
        holes.push(rect);
        steps.push({ kind: "picture", from: from.rect, to: rect });
      }
      const rect = { x: left - 1, y: top, w: right - left + 2, h: Math.max(0, bottom - top) + 1 };
      covers.push({ rect: clip ? intersect(rect, clip) : rect, holes });
    }
    for (const f of d.covered) if (f.page === page) covers.push({ rect: f.rect, holes: [] });
    if (!covers.length && !steps.length) return null;
    const lines = (): TypedLine[] => {
      const end = d.slots[d.slots.length - 1].rows;
      return slots.flatMap((slot) => fitting(d, slot).flatMap((r) => typedLines(r, slot.frag.rect, r === end[end.length - 1])));
    };
    return { covers, clip, texts, bars, reflow: steps, rows: lines };
  }

  /** The typed text drawn over `page` (null when the page shows it already). */
  function patchFor(page: number): TypedPatch | null {
    const s = c.session.value;
    const pt = o.textOf(page);
    if (!s || !pt || c.caughtUp(s)) return null;
    const hit = drawing(s, page);
    if (hit.patch === undefined) hit.patch = hit.d && patchOf(hit.d, page, pt);
    return hit.patch;
  }

  let seen: { patch: TypedPatch; page: DrawnPage } | null = null;
  /** `page` as the user sees it, for the pointer (null: as it is painted). */
  function pageFor(page: number): DrawnPage | null {
    const patch = patchFor(page);
    const pt = o.textOf(page);
    const d = patch && drawing(c.session.value!, page).d;
    if (!patch || !d || !pt) return null;
    const own = d.slots.map((slot) => slot.frag).filter((f) => f.page === page);
    const gone = [...d.slots.flatMap((slot) => slot.absorb), ...d.hidden, ...d.covered].filter((f) => f.page === page);
    if (seen?.patch !== patch) seen = { patch, page: drawnPage(pt, o.fragmentsOf(page), d.text, patch, own, gone) };
    return seen.page;
  }

  /** The caret's bar while typing (undefined when the page caret draws it). */
  function caretFor(page: number): CaretBar | null | undefined {
    const s = c.session.value;
    const l = o.layout.value;
    if (!s?.owned || !l) return undefined;
    if (c.caughtUp(s)) {
      const at = caretOfOffset(l, s.paragraph, s.caret, o.textOf, o.fragmentsOf);
      if (at === "missing" || !at || at.page !== page) return null;
      if (offsetToCaret(o.textOf(page), o.fragmentsOf(page), s.paragraph, s.caret)) return caretBox(o.textOf(page), at);
    }
    // Drawn from the pages it is on: a page of its own only in a header.
    const d = drawing(s, page).d;
    if (!d?.caret) return null;
    const { slot, row, x } = d.caret;
    if (d.unsure.has(row)) return null;
    const { over } = d;
    const goes = over?.slot === slot && row.top >= over.from.top - 0.01;
    if (!goes) return slot.frag.page === page && row.bottom > row.top ? { x, y: topOf(row), h: row.ascent + row.descent } : null;
    return slot.frag.page === page - 1 ? spilledCaret(s, page, { x, dy: topOf(row) - topOf(over!.from), h: row.ascent + row.descent }) : null;
  }

  /** The caret whose line no longer fits the page before `page`: at the top of the body text
   * that follows the paragraph there, where the new layout puts that line. */
  function spilledCaret(s: Session, page: number, spill: { x: number; dy: number; h: number }): CaretBar | null {
    const v = c.shown(s);
    if (!v) return null;
    const stories = o.layout.value?.storyBase ?? Number.MAX_SAFE_INTEGER;
    const tops = o.fragmentsOf(page).filter((f) => f.paragraph >= v.paragraph && f.paragraph < stories && !f.cell);
    if (!tops.length) return null;
    const top = Math.min(...tops.map((f) => f.rect.y));
    // The first painted line there: the caret's box starts at a line's top, as the page caret's.
    const line = o.textOf(page)?.lines.find((r) => r.top >= top - 0.5 && r.chars.length);
    return { x: spill.x, y: (line && line.top < top + spill.h ? line.top : top) + spill.dy, h: spill.h };
  }

  return { patchFor, pageFor, caretFor, asking, reset: answers.reset };
}
