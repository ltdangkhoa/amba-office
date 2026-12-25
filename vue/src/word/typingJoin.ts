/**
 * Deleting across paragraph marks and breaks while typing in the Word page view.
 * Every case shows its result at once and writes the file beside the input queue,
 * after the text before it (`TypingCore.chain`); nothing waits for a save or a layout:
 *
 * - Backspace at a paragraph's start and Delete at its end join it with the neighbour: the
 *   joined paragraph is the session right away, drawn with the joined text over the page
 *   (`PendingJoin`; on another page or column the taken-in paragraph is hidden and the page
 *   below it moves up). Joins across a table cell's edge or a section break are refused at
 *   once; a refused write gives the caret back with what was typed since.
 * - Backspace right after a page or column break, or Delete right before one, removes it; a
 *   paragraph that held only the break goes with it and the paragraph after it moves up,
 *   keeping its own style. Delete at the end before a paragraph that opens with a break joins
 *   them (the break stays inside the joined paragraph, as in Word).
 * - Backspace before an Enter the layout does not show yet takes the Enter back.
 * - A selection across paragraphs is checked by the file, then removed and its ends joined in
 *   one write and one undo step (Delete, Backspace, typing over it, cut).
 */
import { storyKey } from "./storyTarget";
import type { DocCaret } from "./caretNav";
import type { DocxRange } from "./types";
import { cellKey } from "./textChange";
import { cpLength, cpSlice, utf16ToCp } from "./typingModel";
import { ownSide, type Refusal } from "./typingHeld";
import type { JoinMark, PendingJoin, PendingSplit, Session, TypingCore } from "./typingSession";
import { enterBack } from "./typingSeen";
import { sessionAddress, storyFrom } from "./typingSure";
import { paragraphBreaks } from "./wordDoc";

type Links = [number, number][];
const shift = (r: Links, n: number): Links => r.map(([x, y]) => [x + n, y + n]);

/** One join drawn at once: paragraphs `top..top + count` of the shown layout as one, the text
 * above the junction `a`, below it `b`; `drop` (a file index) removes that break paragraph
 * instead of merging. */
interface JoinSpec {
  s: Session;
  dir: 1 | -1;
  top: number;
  count: number;
  chained: boolean;
  /** The neighbour joined, shown index. */
  other: number;
  a: string;
  b: string;
  drop?: number;
}

export function typingJoins(c: TypingCore) {
  const { o, ed } = c;
  const st = c.pending;

  const linksOf = (paragraph: number, text: string): Links => {
    const k = ed.checked(paragraph, text);
    return k?.ok ? utf16ToCp(text, k.links) : [];
  };
  const breaksOf = (paragraph: number): number[] => {
    const l = o.layout.value;
    return l ? (paragraphBreaks(l).get(paragraph) ?? []) : [];
  };
  const sectionEnd = (paragraph: number) => !!o.layout.value?.sectionEnds?.includes(paragraph);

  /** The shown layout has the file's paragraph indexes (no Enter or join pending). */
  function indexesShown(): boolean {
    const l = o.layout.value;
    return !!l && !c.beforeSplit() && !c.blocked.has(l.fileVersion) && !st.joining?.waiting;
  }

  /** How paragraphs `top..top + count` of the shown layout join: at once, refused (a table
   * cell's edge), or by waiting for the file (a table cell across pages). */
  function joinPlace(top: number, count: number): "now" | "refuse" | "wait" {
    const frags = Array.from({ length: count + 1 }, (_, i) => c.paraFrags(top + i));
    if (frags.some((fs) => !fs.length)) return "wait";
    const cells = frags.flat().map(cellKey);
    if (cells.every((k) => !k)) return "now";
    if (cells.some((k) => !k)) return "refuse";
    if (new Set(frags.flat().map((f) => f.page)).size > 1) return "wait";
    return new Set(cells).size === 1 ? "now" : "refuse";
  }

  /** Backspace at the start (−1) or Delete at the end (1) of `s`: joined at once; false when
   * only the file can tell (the caller joins by waiting for it). */
  function joinAtOnce(s: Session, dir: 1 | -1): boolean {
    const l = o.layout.value;
    if (!l || c.beforeSplit()) return false;
    const j = st.joining;
    const chained = !!j && s.via === j && c.beforeJoin();
    if (!chained && (c.blocked.has(l.fileVersion) || j?.waiting)) return false;
    const top0 = chained ? j!.paragraph : s.paragraph;
    const count0 = chained ? j!.count : 0;
    const other = dir < 0 ? top0 - 1 : top0 + count0 + 1;
    // A header, footer, text box or note never joins what lies outside it, and the body's
    // last paragraph has none after it (story paragraphs follow the body's ids): its edge.
    if (other >= 0 && storyKey(l, other) !== storyKey(l, s.paragraph)) {
      ed.notify("word_type_join_edge", true);
      return true;
    }
    const t = c.layoutText(other);
    if (other < 0 || t === null) return false;
    if (!c.mayJoin(s, dir, t)) return true;
    const top = dir < 0 ? other : top0;
    const place = joinPlace(top, count0 + 1);
    if (place === "refuse") {
      ed.notify("word_type_join_refused", true);
      return true;
    }
    if (place === "wait") return false;
    // The neighbour's own refusal, when the file told it already.
    const known = ed.checked(s.paragraph + dir, t);
    if (known && !known.ok) {
      ed.showError(known.error, true);
      return true;
    }
    startJoin({ s, dir, top, count: count0 + 1, chained, other, a: dir < 0 ? t : s.text, b: dir < 0 ? s.text : t });
    return true;
  }

  function startJoin(j: JoinSpec) {
    const { s, dir, a, b } = j;
    void c.save();
    const p = st.joining;
    const pending: PendingJoin = j.chained && p ? p : { paragraph: s.paragraph, count: 0, waiting: 0 };
    const was = { paragraph: pending.paragraph, count: pending.count };
    Object.assign(pending, { paragraph: j.top, count: j.count, waiting: pending.waiting + 1 });
    st.joining = pending;
    const { owned, aim } = s;
    s.owned = false;
    const n = cpLength(a);
    const first = dir < 0 ? s.paragraph - 1 : s.paragraph;
    const otherText = dir < 0 ? a : b;
    const otherLinks = linksOf(s.paragraph + dir, otherText);
    // A dropped break paragraph has no break left.
    const otherBreaks = j.drop !== undefined && !otherText ? [] : breaksOf(j.other);
    const ownBreaks = j.drop !== undefined && !s.text ? [] : s.breaks;
    const [la, lb, ba, bb] = dir < 0 ? [otherLinks, s.links, otherBreaks, ownBreaks] : [s.links, otherLinks, ownBreaks, otherBreaks];
    const mark: JoinMark = { failed: false, from: s, a, b, dir, ...(j.drop === undefined ? {} : { drop: j.other === j.drop ? "other" : "own" }) };
    const merged: Session = {
      paragraph: first,
      saved: a + b,
      text: a + b,
      caret: n,
      range: null,
      links: [...la, ...shift(lb, n)],
      breaks: [...ba, ...bb.map((k) => k + n)],
      owned,
      aim,
      via: pending,
      joined: mark,
      story: s.story,
      seen: c.joinedSeen(s, dir, otherText),
    };
    c.session.value = merged;
    c.chain(() => writeJoin(j, merged, pending, was, mark));
  }

  /** Writes one join. Refused: the paragraph the key was pressed in takes the caret back. */
  async function writeJoin(j: JoinSpec, merged: Session, pending: PendingJoin, was: { paragraph: number; count: number }, mark: JoinMark) {
    const { s, dir, a, b } = j;
    const first = merged.paragraph;
    const before = c.versions();
    const sent = c.sent();
    const gone = c.dead(s);
    let res: { fileVersion: string; text: string } | null = null;
    let why: Refusal | undefined;
    if (!gone && s.saved === (dir < 0 ? b : a)) {
      if (j.drop !== undefined) {
        const drop = j.drop;
        const r = await c.tried(() => ed.writeBreak(drop, "", 0, true), s);
        if (!r) why = c.why();
        if (r) {
          res = { fileVersion: r.fileVersion, text: a + b };
          ed.push({ kind: "break", paragraph: j.drop, at: 0, text: "", after: r.text, dropped: true, revision: r.revisionId });
        }
      } else {
        const answer = await ed.check(dir < 0 ? first : first + 1, dir < 0 ? a : b);
        // A file that is busy or does not say: the write waits for it, and finds out.
        if (!answer.ok && answer.error.kind !== "busy") {
          ed.showError(answer.error, true);
          why = { reason: answer.error.kind === "conflict" ? "conflict" : "refused", ...sent };
        } else if ((res = await c.tried(() => ed.writeMerge(first, a, b, sessionAddress(s, first)), s).then((r) => r && (ed.push({ kind: "merge", paragraph: first, first: a, second: b, revision: r.revisionId }), r)))) {
          // The neighbour's links, now known (the keys typed meanwhile are kept).
          const known = utf16ToCp(dir < 0 ? a : b, answer.ok ? answer.links : []);
          if (merged.text === merged.saved) merged.links = dir < 0 ? [...known, ...shift(s.links, cpLength(a))] : [...s.links, ...shift(known, cpLength(a))];
        } else why = c.why();
      }
    }
    pending.waiting--;
    if (res) {
      const done = res;
      [...before, ...ed.ownVersions()].forEach((v) => v !== done.fileVersion && c.blocked.add(v));
      if (merged.saved !== done.text && merged.text === merged.saved) merged.text = done.text;
      merged.saved = done.text;
      mark.done = true;
    } else {
      mark.failed = true;
      const mine = c.session.value?.via === pending;
      if (why && !(mine && carries(j, why)) && c.hold(merged, why)) return;
      if (!gone) {
        Object.assign(pending, was);
        if (mine) carryBack(c.session.value!, s, a, b, dir);
      }
      c.rescue();
    }
    if (st.joining === pending && !pending.waiting && !pending.count) st.joining = null;
    c.touch();
    c.settle();
  }

  /** The file does not take the join, and what was typed since goes back with the caret. */
  const carries = (j: Pick<JoinMark, "a" | "b" | "dir">, w: Refusal) => w.reason === "refused" && !!c.session.value?.owned && !!ownSide(j, c.session.value.text, c.session.value.caret);

  /** A refused join: the paragraph the key was pressed in takes the caret back, with what was
   * typed into the joined text since when it all stands on its side of the junction. */
  function carryBack(cur: Session, s: Session, a: string, b: string, dir: 1 | -1) {
    if (s.saved !== (dir < 0 ? b : a)) {
      // Its own text was not written either: the file's text stays.
      c.session.value = null;
      return;
    }
    const own = cur.text !== cur.saved || cur.caret !== cpLength(a) ? ownSide({ a, b, dir }, cur.text, cur.caret) : null;
    const text = own?.text ?? null;
    const caret = own?.caret ?? (dir < 0 ? 0 : cpLength(s.text));
    // Unless the user has put it elsewhere.
    Object.assign(s, { owned: cur.owned, aim: cur.aim, left: cur.left, caret, range: null });
    if (text !== null && text !== s.text) {
      s.text = text;
      c.scheduleSave();
    }
    c.session.value = s;
  }

  /** Backspace at the start of a paragraph an Enter made that the layout does not show yet:
   * the Enter is taken back at once and the file's join written after its split. */
  function unsplitAtOnce(s: Session): boolean {
    const sp = st.split;
    const made = s.made;
    if (!sp || s.origin !== sp || !made || !c.beforeSplit() || !sp.head.endsWith("\n")) return false;
    const parts = sp.head.slice(0, -1).split("\n");
    const a = parts[parts.length - 1];
    const b = s.text;
    const was = sp.head;
    void c.save();
    sp.head = made.head;
    sp.waiting++;
    const { owned, aim } = s;
    s.owned = false;
    const n = cpLength(a);
    const mark: JoinMark = { failed: false, from: s, a, b, dir: -1, unsplit: true };
    const merged: Session = {
      paragraph: s.paragraph - 1,
      saved: a + b,
      text: a + b,
      caret: n,
      range: null,
      links: [...made.links, ...shift(s.links, n)],
      breaks: [...made.breaks, ...s.breaks.map((k) => k + n)],
      owned,
      aim,
      item: s.item,
      origin: sp,
      made: made.prev,
      joined: mark,
      story: s.story,
      seen: enterBack(s),
    };
    c.session.value = merged;
    c.chain(() => writeUnsplit(s, merged, sp, was, mark, a, b));
    return true;
  }

  async function writeUnsplit(s: Session, merged: Session, sp: PendingSplit, was: string, mark: JoinMark, a: string, b: string) {
    const before = c.versions();
    const gone = c.dead(s) || c.dead(merged);
    const sent = !gone && s.saved === b;
    const res = sent ? await c.tried(() => ed.writeMerge(merged.paragraph, a, b, sessionAddress(s, merged.paragraph)), s) : null;
    sp.waiting--;
    if (res) {
      [...before, ...ed.ownVersions()].forEach((v) => v !== res.fileVersion && c.blocked.add(v));
      ed.push({ kind: "merge", paragraph: merged.paragraph, first: a, second: b, revision: res.revisionId });
      if (merged.saved !== res.text && merged.text === merged.saved) merged.text = res.text;
      merged.saved = res.text;
      mark.done = true;
    } else {
      mark.failed = true;
      const mine = c.session.value === merged;
      if (sent && !(mine && carries(mark, c.why())) && c.hold(merged)) return;
      if (!gone) {
        sp.head = was;
        if (mine) carryBack(merged, s, a, b, -1);
      }
      c.rescue();
    }
    if (st.split === sp && !sp.waiting && !sp.head) st.split = null;
    c.touch();
    c.settle();
  }

  /** Backspace at a paragraph's start after a paragraph ending in a break: the break goes; a
   * paragraph that held only the break goes with it, the text below moving up at once. */
  function neighbourBreak(s: Session, dir: 1 | -1): boolean {
    // Delete at the end before a paragraph that opens with a break joins them, as Word does;
    // the break then stands inside the joined paragraph.
    if (dir > 0 || !indexesShown()) return false;
    const other = s.paragraph + dir;
    const t = c.layoutText(other);
    if (other < 0 || t === null) return false;
    const at = dir < 0 ? cpLength(t) : 0;
    const bs = breaksOf(other);
    if (!bs.includes(at)) return false;
    if (!c.mayJoin(s, dir, t)) return true;
    const top = Math.min(other, s.paragraph);
    if (!t && bs.length === 1 && !sectionEnd(other) && joinPlace(top, 1) === "now") {
      startJoin({ s, dir, top, count: 1, chained: false, other, a: dir < 0 ? "" : s.text, b: dir < 0 ? s.text : "", drop: other });
      return true;
    }
    c.chain(async () => {
      const res = await c.tried(() => ed.writeBreak(other, t, at, false, () => place(s)), s);
      if (!res && c.hold(s)) return;
      if (res) ed.push({ kind: "break", paragraph: other, at, text: t, after: t, dropped: false, revision: res.revisionId });
    });
    return true;
  }

  /** Where the page caret goes after a write while `s` types (null: it stays). */
  const place = (s: Session) => (c.session.value === s && s.owned ? { paragraph: s.paragraph, offset: s.caret } : null);

  /** Backspace right after or Delete right before a break at the caret of `s`. */
  function breakAt(s: Session): void {
    const at = s.caret;
    const next = c.layoutText(s.paragraph + 1);
    // A paragraph holding only this break goes: the one below takes its place at once.
    if (!s.text && s.breaks.length === 1 && next !== null && indexesShown() && !sectionEnd(s.paragraph) && joinPlace(s.paragraph, 1) === "now") {
      return startJoin({ s, dir: 1, top: s.paragraph, count: 1, chained: false, other: s.paragraph + 1, a: "", b: next, drop: s.paragraph });
    }
    const i = s.breaks.indexOf(at);
    s.breaks = s.breaks.filter((_, k) => k !== i);
    const mark = { at };
    s.going = [...(s.going ?? []), mark];
    c.touch();
    c.chain(async () => {
      // The text typed before it is written first: the break's place is then the file's.
      for (let k = 0; k < 3 && s.text !== s.saved && !c.dead(s) && c.session.value === s; k++) await c.write(s);
      const text = s.saved;
      const ok = !c.dead(s) && s.text === text;
      const res = ok ? await c.tried(() => ed.writeBreak(s.paragraph, text, mark.at, false, () => place(s)), s) : null;
      if (ok && !res && c.hold(s)) return;
      s.going = (s.going ?? []).filter((g) => g !== mark);
      if (res) ed.push({ kind: "break", paragraph: s.paragraph, at: mark.at, text, after: text, dropped: false, revision: res.revisionId });
      else s.breaks = [...s.breaks, mark.at].sort((x, y) => x - y);
      c.touch();
    });
  }

  /** At the edge of `s` (no character to remove): a pending Enter, a break or a join. */
  function edge(s: Session, dir: 1 | -1): boolean {
    if (dir < 0 && unsplitAtOnce(s)) return true;
    if (neighbourBreak(s, dir)) return true;
    return joinAtOnce(s, dir);
  }

  /** A selection across paragraphs (`ends` in document order): checked by the file, then
   * removed at once (the page selection collapses at its start) and written beside the queue.
   * Refused: the selection stays and nothing is typed; in a file that is busy, was changed or does
   * not say, the write finds out and the text is kept. */
  async function deleteRange(start: DocCaret | undefined, ends: { paragraph: number; offset: number }[]): Promise<Session | null> {
    const [f, t] = ends;
    const a = c.layoutText(f.paragraph);
    const z = c.layoutText(t.paragraph);
    if (a === null || z === null || t.paragraph <= f.paragraph) {
      ed.notify("word_type_range_refused", true);
      return null;
    }
    const range: DocxRange = { from: f.paragraph, fromText: a, fromOffset: f.offset, to: t.paragraph, toText: z, toOffset: t.offset };
    const sure = c.sure();
    if (!(await ed.checkRange(range))) return null;
    const text = cpSlice(a, 0, f.offset) + cpSlice(z, t.offset);
    const n = f.offset;
    const pending: PendingJoin = { paragraph: f.paragraph, count: t.paragraph - f.paragraph, waiting: 1 };
    st.joining = pending;
    const links: Links = [...linksOf(f.paragraph, a).filter(([, y]) => y <= n), ...shift(linksOf(t.paragraph, z).filter(([x]) => x >= t.offset), n - t.offset)];
    const breaks = [...breaksOf(f.paragraph).filter((k) => k < n), ...breaksOf(t.paragraph).filter((k) => k >= t.offset).map((k) => k - t.offset + n)];
    const mark: JoinMark = { failed: false, a: "", b: "", dir: 1, removed: { count: t.paragraph - f.paragraph + 1, ends: [a, z], from: n } };
    const s: Session = { paragraph: f.paragraph, saved: text, text, caret: n, range: null, links, breaks, owned: ed.aims.current(), aim: ed.aims.who(), via: pending, joined: mark, cut: true, sure, story: storyFrom(sure.layout, f.paragraph) };
    c.session.value = s;
    if (start && s.owned) o.setCaret(start);
    c.chain(async () => {
      const before = c.versions();
      const res = await c.tried(() => ed.writeRange(range), s);
      pending.waiting--;
      if (res) {
        [...before, ...ed.ownVersions()].forEach((v) => v !== res.fileVersion && c.blocked.add(v));
        s.cutStep = { kind: "range", range, merged: res.text, revision: res.revisionId };
        ed.push(s.cutStep);
        if (s.saved !== res.text && s.text === s.saved) s.text = res.text;
        s.saved = res.text;
        mark.done = true;
      } else {
        // Checked a moment ago: only a busy or changed file gets here. The file's text stays, and
        // what was typed over the selection is kept.
        mark.failed = true;
        if (c.hold(s)) return;
        pending.count = 0;
        const mine = c.session.value === s;
        if (mine && !s.composing) c.session.value = null;
        if (!mine || !s.composing) c.rescue();
      }
      if (st.joining === pending && !pending.waiting && !pending.count) st.joining = null;
      c.touch();
      c.settle();
    });
    return s;
  }

  /** A join only the file can tell (a table cell's paragraphs across pages, a join after an
   * Enter not laid out yet): the text is saved, then joined and laid out again. */
  async function joinAfterSave(s: Session, dir: 1 | -1) {
    await c.save();
    if (c.session.value !== s || s.held || !(await c.waitFresh())) return c.halt();
    const first = dir < 0 ? s.paragraph - 1 : s.paragraph;
    const a = c.layoutText(first);
    const b = c.layoutText(first + 1);
    if (first < 0 || a === null || b === null) return;
    if (!c.mayJoin(s, dir, dir < 0 ? a : b)) return;
    const other = dir < 0 ? first : first + 1;
    const answer = await ed.check(other, dir < 0 ? a : b);
    if (!answer.ok && answer.error.kind !== "busy") return (c.halt(), ed.showError(answer.error, true));
    const known = answer.ok ? answer.links : [];
    const before = c.versions();
    const res = await c.tried(() => ed.writeMerge(first, a, b), s);
    if (!res) return c.halt();
    before.forEach((v) => c.blocked.add(v));
    ed.push({ kind: "merge", paragraph: first, first: a, second: b, revision: res.revisionId });
    const la = utf16ToCp(a, dir < 0 ? known : []);
    const lb = utf16ToCp(b, dir > 0 ? known : []);
    const n = cpLength(a);
    const links: Links = [...(dir < 0 ? la : s.links), ...shift(dir < 0 ? s.links : lb, n)];
    const breaks = [...breaksOf(first), ...breaksOf(first + 1).map((k) => k + n)];
    c.session.value = { paragraph: first, saved: res.text, text: res.text, caret: res.junction, range: null, links, breaks, owned: s.owned, aim: s.aim, left: s.left, sure: { ...c.sure(), layout: null }, story: s.story, seen: c.joinedSeen(s, dir, dir < 0 ? a : b) };
  }

  return { edge, breakAt, deleteRange, joinAfterSave };
}
