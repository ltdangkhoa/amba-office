/**
 * Caret keys while a typed text is not saved (`typingHeld`): they move the caret as they do elsewhere, or the
 * letters behind them would go where it was before. In the kept text it goes by the lines the user sees
 * (`DrawnPage`). Out of it, the keys behind have a place of their own, as after a click; back in it where that
 * is certain, else they stay a text beside it.
 */
import type { Aim } from "./caretAim";
import type { DocxPageLayout } from "./types";
import { caretX } from "./caretNav";
import { movedOffset } from "./ownTrail";
import { allTables, cellOfParagraph } from "./tableTarget";
import { cellSpot } from "./typedKeys";
import { typedCaret, type DrawnPage, type TypedLine } from "./typedPage";
import type { typingAim } from "./typingAim";
import type { TypingHeld } from "./typingHeld";
import type { TakenAt } from "./typingTaken";
import { cpLength, stepGrapheme, stepWordIn } from "./typingModel";
import type { Session, TypingCore } from "./typingSession";
import { caretOfOffset } from "./useWordEditView";
import { paragraphTexts } from "./wordDoc";

const BACK = new Set(["ArrowLeft", "ArrowUp", "Home", "PageUp"]);

type At = { paragraph: number; offset: number };
interface Way {
  s: Session;
  aim: Aim;
  /** The places ↑ and ↓ led to, from the one it left the text at, and the way to each; null: it is not to be told
   * whether it comes back there. */
  trail: { at: At; dir: number }[] | null;
  /** The letters typed at other places: the page does not draw them, so its caret is not behind them. */
  others: number;
  /** ↑ or ↓ moved it, by a column that the letters not drawn may have changed. */
  lines: boolean;
}
const same = (a: At, b: At) => a.paragraph === b.paragraph && a.offset === b.offset;

/** The last place in a drawn line: before the space it wraps at. */
function lastIn(l: TypedLine, text: string): number {
  let i = l.at.length - 1;
  if (l.wraps) for (const cps = Array.from(text); i > 0 && /\s/.test(cps[l.at[i] - 1] ?? ""); ) i--;
  return i;
}

export function typingAway(core: Pick<TypingCore, "o" | "ed" | "touch" | "paraFrags">, held: Pick<TypingHeld, "kept" | "placed" | "others" | "missed" | "caretAt">, aiming: Pick<ReturnType<typeof typingAim>, "typed" | "at" | "nav" | "run">, pageFor: (page: number) => DrawnPage | null) {
  const { o, ed } = core;
  /** The way of the caret since it left the text of `s`, or since a click. */
  let way: Way | null = null;
  /** The caret is in a row that was not added: its cell there, and how many it would have. */
  let row: { aim: Aim; col: number; cols: number } | null = null;
  /** The column ↑ and ↓ keep in the kept text. */
  let goal: { s: Session; caret: number; x: number } | null = null;

  /** The drawn line the caret of `s` is in. */
  function drawnAt(s: Session): { d: DrawnPage; line: number; index: number } | null {
    if (!held.placed(s)) return null;
    for (const page of new Set(core.paraFrags(s.paragraph).map((f) => f.page))) {
      const d = pageFor(page);
      const c = d && typedCaret(d, s.caret);
      if (d && c) return { d, ...c };
    }
    return null;
  }

  /** The column ↑ and ↓ go by from the drawn line `at`. */
  const column = (s: Session, own: TypedLine, index: number) => (goal?.s === s && goal.caret === s.caret ? goal.x : caretX(own, index));

  /** Where the key leads within the text of `s`; null: out of it, or that cannot be told. */
  function within(s: Session, e: KeyboardEvent): number | null {
    if (e.shiftKey) return null;
    const dir = BACK.has(e.key) ? -1 : 1;
    const [mod, side] = [e.metaKey || e.ctrlKey, e.key === "ArrowLeft" || e.key === "ArrowRight"];
    if (side && !mod) {
      const to = (e.altKey ? stepWordIn : stepGrapheme)(s.text, s.caret, dir);
      return to === s.caret ? null : to;
    }
    const at = drawnAt(s);
    if (!at) return null;
    const own = at.d.from[at.line] as TypedLine;
    if (side || (!mod && (e.key === "Home" || e.key === "End"))) return own.at[dir < 0 ? 0 : lastIn(own, s.text)];
    if (mod || (e.key !== "ArrowUp" && e.key !== "ArrowDown")) return null;
    const x = column(s, own, at.index);
    const next = at.d.from[at.line + dir];
    if (!next || !("at" in next)) return null;
    const far = next.at.slice(0, lastIn(next, s.text) + 1).map((_, i) => Math.abs(caretX(next, i) - x));
    const caret = next.at[far.indexOf(Math.min(...far))];
    goal = { s, caret, x };
    return caret;
  }

  /** The caret is in the kept text, at `caret` or with all of it selected. */
  function enter(s: Session, caret: number, all = false) {
    Object.assign(s, { owned: ed.aims.current(), aim: ed.aims.who(), left: undefined, before: undefined, caret, range: all && s.text ? [0, cpLength(s.text)] : null });
    way = null;
    core.touch();
  }

  const begun = (s: Session): Way => ({ s, aim: ed.aims.who(), trail: null, others: held.others(ed.aims.who()), lines: false });
  /** The way so far; letters typed since then end what is known of it. */
  function walked(s: Session): Way {
    const aim = ed.aims.who();
    if (way?.s !== s || way.aim !== aim) way = { ...begun(s), others: 0 };
    if (way.others !== held.others(aim)) way.trail = null;
    return way;
  }
  /** Whether the page's caret is where it would be with all letters drawn. */
  const sure = (w: Way) => !w.lines && w.others === held.others(w.aim);
  /** ↑ or ↓ led to `at`: true when that is where the caret left the text, by the same way back. */
  function cameBack({ trail }: Way, dir: number, at: At): boolean {
    if (!trail) return false;
    const [before, last] = [trail[trail.length - 2], trail[trail.length - 1]];
    if (before && last.dir === -dir && same(before.at, at)) trail.pop();
    else trail.push({ at, dir });
    return trail.length === 1;
  }

  /** ↑ or ↓ from `a` led into an empty paragraph (`b`), whatever the column: a cell of the same one, or text below
   * text. `told`: the page draws all that is typed at `a`; else its caret is in the last line only at its end. */
  function onlyPlace(a: At & { l: DocxPageLayout }, b: At & { l: DocxPageLayout }, dir: number, told: boolean): boolean {
    const texts = paragraphTexts(b.l);
    if (a.l !== b.l || a.paragraph === b.paragraph || texts.get(b.paragraph)?.text !== "") return false;
    if (!told && (dir < 0 || a.offset !== cpLength(texts.get(a.paragraph)?.text ?? ""))) return false;
    const [from, to] = [cellSpot(b.l, a.paragraph), cellSpot(b.l, b.paragraph)];
    return !to || (!!from && from.table === to.table && from.col === to.col && from.colSpan === to.colSpan);
  }

  /** The page has the caret, at `at` of the pages shown; null: that is not known. */
  function toPage(at: At | null) {
    const l = o.layout.value;
    if (ed.aims.current()) {
      const c = l && at ? caretOfOffset(l, at.paragraph, at.offset, o.textOf, o.fragmentsOf) : null;
      if (c && c !== "missing") ed.aims.quietly(() => o.setCaret(c));
      else o.dropCaret?.();
      ed.pendingCaret.value = null;
    } else ed.aims.who().place = l && at ? { ...at, version: l.fileVersion } : null;
  }

  /** Where the caret of `s` is on the page, which does not have its text. */
  function onPage(s: Session): At | null {
    const offset = held.placed(s) ? movedOffset(s.text, s.saved, s.caret) : null;
    return offset === null ? null : { paragraph: s.paragraph, offset };
  }

  const gone = { owned: false, aim: undefined, left: undefined, range: null };
  /** The caret goes out of the kept text: the page has it, where that text was typed. */
  function leave(s: Session) {
    const at = onPage(s);
    way = { ...begun(s), trail: at && [{ at, dir: 0 }] };
    toPage(at);
    Object.assign(s, gone);
    core.touch();
  }

  /** An undo leaves the caret in the kept text, or at another place of the pages. */
  function toCaret(s: Session, to: "kept" | TakenAt | null) {
    if (to) row = null;
    if (to === "kept") {
      toPage(onPage(s));
      return enter(s, s.caret);
    }
    way = begun(s);
    toPage(to && to.l === o.layout.value ? { paragraph: to.paragraph, offset: to.offset } : null);
    Object.assign(s, gone);
    core.touch();
  }

  /** The page's caret when it is in the paragraph of `s` again. */
  function inside(s: Session) {
    const at = held.kept() === s && held.placed(s) ? aiming.at() : null;
    return at && at.l === o.layout.value && at.paragraph === s.paragraph ? at : null;
  }

  /** A caret key while there is a kept text. */
  async function key(e: KeyboardEvent): Promise<void> {
    const s = held.kept()!;
    const had = aiming.typed() === s;
    let drawn = true;
    if (had) {
      const to = within(s, e);
      if (to !== null) return enter(s, to);
      drawn = !!drawnAt(s);
      leave(s);
    }
    const dir = BACK.has(e.key) ? -1 : 1;
    const mod = e.metaKey || e.ctrlKey;
    const upDown = e.key === "ArrowUp" || e.key === "ArrowDown";
    const line = upDown && !mod && !e.altKey && !e.shiftKey;
    const from = aiming.at();
    const w = walked(s);
    const was = sure(w);
    const steady = !w.lines && drawn;
    await aiming.nav(e);
    const to = aiming.at();
    const back = line && !!to && cameBack(w, dir, to);
    if (!line || !to) w.trail = null;
    // The ends of the whole text are the same wherever it comes from.
    if (mod && upDown) Object.assign(w, { lines: false, others: held.others(w.aim) });
    else if (line && steady && from && to && onlyPlace(from, to, dir, was)) Object.assign(w, { lines: false, others: held.others(w.aim) });
    else if (line || e.key.startsWith("Page")) w.lines = true;
    const at = inside(s);
    if (!at || at.range || e.shiftKey) return;
    const [first, last] = [at.offset === 0, at.offset === cpLength(s.saved)];
    const side = !had && (e.key === "ArrowLeft" || e.key === "ArrowRight");
    // Over its edge, or to the end of all text.
    if (side ? was && (dir > 0 ? first : last) : mod && upDown && (dir < 0 ? first : last)) return enter(s, dir < 0 === side ? cpLength(s.text) : 0);
    if (!had) return back ? enter(s, s.caret) : undefined;
    if ((e.key === "PageUp" || e.key === "PageDown") && (dir < 0 ? first : last)) return enter(s, dir < 0 ? 0 : cpLength(s.text));
    // Nowhere to go: the caret stayed.
    if (!line && from?.offset === at.offset) return enter(s, s.caret);
    // No line above or below it: the end of its own.
    const end = line && (dir < 0 ? first : last) ? drawnAt(s) : null;
    const own = end?.d.from[end.line];
    if (!end || !own || !("at" in own)) return;
    const x = column(s, own, end.index);
    enter(s, own.at[dir < 0 ? 0 : own.at.length - 1]);
    goal = { s, caret: s.caret, x };
  }

  /** Tab and ⇧Tab in a table: `job` moves the caret to another cell (false: it would add a row, which is not done; null:
   * it did nothing). `late`: pressed before the text was kept, so the keys behind it were meant for that row. */
  async function tab(job: () => Promise<boolean | null>, back: boolean, late: boolean): Promise<void> {
    const s = held.kept()!;
    const had = aiming.typed() === s;
    // Where the caret stays, so does the selection.
    const all = !had || !!s.range;
    if (had) leave(s);
    const w = walked(s);
    w.trail = null;
    if (row?.aim === w.aim && !had) {
      row.col += back ? -1 : 1;
      if (row.col === row.cols) (row.col = 0), held.missed(false);
      return;
    }
    let moved: boolean | null = null;
    const from = held.caretAt();
    await aiming.run(async () => (moved = await job()));
    if (moved === false && late) {
      held.missed(had, from);
      const table = from && allTables(from.l);
      const last = table && cellOfParagraph(table, from.paragraph);
      row = last ? { aim: w.aim, col: 0, cols: table[last.table].cells.filter((c) => c.row === last.cell.row).length } : null;
      // Counted from the last cell, the next Tab would lead to a cell the user did not mean.
      toPage(null);
    }
    // A cell begins where it does, whatever was typed in the one before.
    w.others = held.others(w.aim);
    // The first cell has none before it: the caret stayed.
    if (moved && inside(s)) enter(s, all ? cpLength(s.text) : s.caret, all);
  }

  /** Whether a letter typed now is told its place by the page: no key went on from a place the page does not show. */
  const certain = () => !way || way.aim !== ed.aims.who() || sure(way);

  return { key, tab, certain, toCaret };
}
