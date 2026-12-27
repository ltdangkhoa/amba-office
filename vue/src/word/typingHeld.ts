/**
 * Typed text whose write was refused (`useWordTyping`): it is never dropped. A busy file is tried
 * again once it is free, for as long as a spreadsheet's cell waits; after that, or when the file
 * was changed by someone else or could not be written, the session keeps the text (`Session.held`),
 * the writes behind it are given up and only the user saves, copies or discards it.
 *
 * The text is put back only into the paragraph it was typed in, unchanged (`locate`, `typingPlace`);
 * otherwise, and whenever that paragraph cannot be told for certain, it is there to be copied. Keys go on into it, an Enter as a line break of the text.
 */
import type { Aim } from "./caretAim";
import { computed, ref, watch } from "vue";
import { IDLE_WAIT_MS } from "amba-office-render";
import type { DocxPageLayout, DocxParagraphEditError } from "./types";
import { isDocRefusal } from "./editErrors";
import { cpLength, cpSlice } from "./typingModel";
import { makesParagraphs, saveLines } from "./typingPaste";
import { cellSpot, joinPlaces, sameSpot, typedPlaces, type CellSpot, type KeySpot, type TypedKey, type TypedPlace } from "./typedKeys";
import { newTexts, originOf, writeTexts, type NewText } from "./typedWrite";
import type { JoinMark, Session, TypingCore } from "./typingSession";
import { changedSpan } from "./textChange";
import { caretEnd, typingTaken, type TakenAt } from "./typingTaken";
import { cameFrom, storyFrom, typingSure } from "./typingSure";
import { findLines, findPlace, placeIn, type Place } from "./typingPlace";
import { caretOfOffset } from "./useWordEditView";
import { paragraphTexts } from "./wordDoc";

/** How often a file is asked again that says it is busy while nobody is known to have it, ms. */
const RETRY_MS = 500;
/** A wait shorter than this, ms, is not told. */
const QUIET_MS = 500;
/** After such a pause, ms, a key into a text that is not saved says so again. */
const PAUSE_MS = 2000;

export type HeldReason = "conflict" | "busy" | "failed" | "refused";

/** The paragraph of a kept text in the shown layout. */
export type HeldPlace = { state: "same" } | { state: "changed"; text: string } | { state: "gone" };

export interface Held {
  reason: HeldReason;
  /** Null until the pages show the file as it is now. */
  place: HeldPlace | null;
  /** Layout versions from before the other writer's change. */
  known: string[];
  /** The version the refused write was based on. */
  base?: string;
  /** Where the paragraph stood when the write was sent; null while that is not known. */
  was: Place | null;
  /** The layout `place` was read from. */
  seen?: DocxPageLayout;
  /** Kept only after a long wait for the file. */
  waited?: boolean;
  /** Where its keys were pressed, and its table cell then. */
  aim?: Aim;
  cell?: CellSpot;
}

/** What was known of the file when a write was sent. */
export interface Sent {
  known: string[];
  base?: string;
  /** The pages shown then, null when they did not have the file's paragraphs. */
  layout: DocxPageLayout | null;
  /** They had the file's texts too, not only its paragraphs. */
  current: boolean;
}

/** Why a write was refused. */
export interface Refusal extends Sent {
  reason: HeldReason;
  /** The file was busy before it said so: keys were typed meanwhile. */
  late?: boolean;
  /** The file stayed busy for as long as a write waits. */
  waited?: boolean;
  /** The paragraph of session `s` could not be told in a version of someone else, so nothing was
   * sent: where it stood before, null when that is not known (`typingSure`). */
  lost?: { s: Session; was: Place | null };
}

/** What a joined text says about the side its key was pressed in; null when it cannot be told. */
export function ownSide(j: Pick<JoinMark, "a" | "b" | "dir">, text: string, caret: number): { text: string; caret: number } | null {
  const cps = Array.from(text);
  const [na, nb] = [cpLength(j.a), cpLength(j.b)];
  if (j.dir < 0 && caret >= na && cps.slice(0, na).join("") === j.a) return { text: cps.slice(na).join(""), caret: caret - na };
  if (j.dir > 0 && cps.length >= nb && caret <= cps.length - nb && cps.slice(cps.length - nb).join("") === j.b) return { text: cps.slice(0, cps.length - nb).join(""), caret };
  return null;
}

export interface OwedParagraph {
  /** The session whose paragraph the file has, as `root.saved`. */
  root: Session;
  /** What it should say; "\n" where an Enter was not written. */
  text: string;
  caret: number;
  /** It belongs to no one paragraph of the file: to be copied only. */
  copy?: boolean;
}

/** The text typed in `s` as text of a paragraph the file has: Enters and joins not written yet are
 * taken back to the session they were pressed in. */
export function owedParagraph(s: Session, text = s.text, caret = s.caret): OwedParagraph {
  const j = s.joined;
  if (j && !j.done) {
    const m = j.from?.made;
    // An Enter taken back before either was written.
    if (j.unsplit && m && !m.done) return owedParagraph(m.from, text, caret);
    const own = j.from ? ownSide(j, text, caret) : null;
    return own ? owedParagraph(j.from!, own.text, own.caret) : { root: s, text, caret, copy: true };
  }
  const m = s.made;
  if (m && !m.done) return owedParagraph(m.from, `${m.part}\n${text}`, cpLength(m.part) + 1 + caret);
  return { root: s, text, caret };
}

/** Whether the typed text of `s` lacks an Enter, a join or a letter in the file; one taken back is not lacking. */
export function lacking(s: Session): boolean {
  const [j, own] = [s.joined, owedParagraph(s)];
  const m = j?.unsplit ? j.from?.made : undefined;
  return !!own.copy || own.text !== own.root.saved || (!!j && !j.done && !(m && !m.done));
}

/** Whether `text` says something `base` does not; an Enter alone is no text. For a text the file
 * does not take (`refused`) only what was typed counts, not what was removed. */
export function worthKeeping(base: string, text: string, reason: HeldReason): boolean {
  const plain = (t: string) => t.replace(/\n/g, "");
  if (reason !== "refused") return plain(text) !== plain(base);
  const { from, to } = changedSpan(base, text, -1);
  return !!plain(cpSlice(text, from, to));
}

/** Where in `saved` stood what `text` has in its place: the end of that. */
const typedAt = (saved: string, text: string) => cpLength(saved) - (cpLength(text) - changedSpan(saved, text, -1).to);

interface Sending {
  off: boolean;
  s?: Session;
  held?: Held;
}

export interface TypingHeldOptions {
  core: Pick<TypingCore, "dead" | "o" | "ed" | "session" | "composition" | "blocked" | "pending" | "touch" | "chain" | "versions" | "save">;
  leaving: () => unknown;
  unwritten: Set<Session>;
  untaken: Set<TypedKey>;
  /** Where the next key goes on the page: its pages and its paragraph there (`typingAim`). */
  at: () => { l: DocxPageLayout; paragraph: number; from?: number; to?: number } | null;
  /** Puts the caret into the kept text `s`, or to a place beside it (null: that is not known). */
  toCaret: (s: Session, at: "kept" | TakenAt | null) => void;
  /** Whether the caret is where it would be if the pages had all that is typed (`typingAway`). */
  certain: () => boolean;
  /** Forgets the keys waiting in the input queue. */
  skip: () => void;
  enqueue: (job: () => Promise<unknown> | unknown) => Promise<unknown>;
  leave: () => Promise<boolean>;
  /** Gives up the writes queued behind a refused one and what is drawn for them. */
  giveUp: () => void;
}

export function typingHeld(c: TypingHeldOptions) {
  const { o, ed, session, touch, chain, versions } = c.core;
  const sure = typingSure(c.core);
  /** Typed at another place before it was known that the text before it is not saved. */
  let behind: TypedKey[] = [];
  const later = () => typedPlaces(behind);
  /** The undo steps of what is kept, and of the text on its way. */
  const taken = typingTaken();
  /** Times a write was given up as the file stayed busy. */
  let waitedOut = 0;
  /** When the last key went into the kept text. */
  let lastKey = 0;
  let loosed = 0;
  /** The last write's refusal. */
  let why: Refusal = { reason: "failed", known: [], layout: null, current: false };
  /** What it refused leaves no text to keep, though the file lacks it (`lacking`). */
  let lacks: HeldReason | null = null;
  /** Keys were taken while another writer has the file: they wait for its end. */
  const waits = ref(false);
  /** Times the waiting text was taken back (`takeBack`): the writes sent before are not sent again. */
  let backs = 0;
  /** Those of the key the input queue is at, when it was pressed. */
  let queued: number | null = null;
  /** An action that cannot wait was refused (`refusing`): where the caret stood, and the last key since. */
  let refused: { moves: number; at: number } | null = null;
  /** Writes that were refused as the file is busy, and are sent again. */
  let locks = 0;
  /** A write has waited for so long that the page says so. */
  const slow = ref(false);
  /** Set while a refused write waits for the file; ends the wait. */
  let wake: (() => void) | null = null;
  /** A kept text the user saves, on its way to the file; `off` once it was discarded. One without
   * line breaks (`s`) is an ordinary text meanwhile, which takes keys; `held` is for the bar. */
  let sending: Sending | null = null;

  const held = () => session.value?.held;
  const reasonOf = (e: DocxParagraphEditError | null): HeldReason => (e && isDocRefusal(e) ? "refused" : e?.kind === "conflict" || e?.kind === "busy" || e?.kind === "refused" ? e.kind : "failed");

  function sent(): Sent {
    const l = o.layout.value;
    return { known: versions(), base: ed.baseVersion(), layout: l && !c.core.blocked.has(l.fileVersion) ? l : null, current: ed.layoutCurrent() };
  }

  /** Resolves true once the file may be written (or the view goes away), false at `deadline`. */
  function free(deadline: Promise<void>): Promise<boolean> {
    return new Promise((resolve) => {
      // Every wait ends itself alone: the deadline goes on into the next one.
      const end = (ok: boolean) => {
        stop();
        if (wake === mine) wake = null;
        resolve(ok);
      };
      const mine = () => end(true);
      const stops = [ed.readOnly, ed.fileBusy.busy].map((b) => watch(b, (r) => !r && end(true), { flush: "sync" }));
      // Nobody tells when a writer the host knows nothing of is done.
      const again = setTimeout(() => !ed.fileBusy.busy.value && end(true), RETRY_MS);
      const stop = () => (clearTimeout(again), stops.forEach((f) => f()));
      wake = mine;
      void deadline.then(() => end(false));
    });
  }

  /** Sends one write; one refused because the file is busy again once it is free. Not sent (again)
   * once `off` says so, nor when the paragraph of `s` is not certain any more. `moved`: someone else changed the file
   * meanwhile, and the caller says what becomes of that; `shown`: the pages have the change. */
  async function tried<T>(call: () => Promise<T | null>, off?: () => boolean, s?: Session, moved?: (shown: boolean) => void): Promise<T | null> {
    const was = s && sure.lost(s);
    const [then, at] = [sent(), queued ?? backs];
    const over = () => at !== backs || !!off?.();
    if (s && was !== undefined) {
      why = { reason: "conflict", ...then, known: [], lost: { s, was } };
      ed.notify("canvas_edit_conflict", true);
      return null;
    }
    let timer: ReturnType<typeof setTimeout> | undefined;
    let telling: ReturnType<typeof setTimeout> | undefined;
    let deadline: Promise<void> | null = null;
    let ended = false;
    let late = 0;
    let written = false;
    try {
      while (!over()) {
        const [others, notice] = [refused, ed.notice.value];
        const res = await (s?.aim && !s.owned ? ed.aims.as(s.aim, call) : call());
        if (res) {
          written = true;
          return res;
        }
        why = { reason: reasonOf(ed.refusal()), ...then };
        if (late && why.reason === "conflict") moved?.(false);
        if (why.reason !== "busy" || c.leaving()) return null;
        // A line says it when that takes long (`writer`), not a notice for every key.
        if (ed.notice.value !== notice && ed.notice.value?.text === "canvas_edit_busy_notice") ed.notice.value = null;
        refused = others;
        if (!late) locks += late = 1;
        telling ??= setTimeout(() => (slow.value = true), QUIET_MS);
        deadline ??= new Promise<void>((r) => (timer = setTimeout(r, IDLE_WAIT_MS))).then(() => void (ended = true));
        // Asked once more at the end of the wait: the last answer may be seconds old by then, and Save would be
        // offered for a file that is still taken. While another writer has it that is known.
        if (ended || (!(await free(deadline)) && ed.fileBusy.busy.value) || over()) {
          why.waited = true;
          waitedOut++;
          if (!over()) ed.notify("canvas_edit_busy_notice", true);
          // The keys behind it are taken: they wait anew, or go into the text that is kept.
          refused = others;
          return null;
        }
        // The pages show another version by now: its paragraphs may be others.
        if (ed.baseVersion() !== then.base) {
          why.reason = "conflict";
          if (moved) moved(true);
          else ed.notify("canvas_edit_conflict", true);
          return null;
        }
      }
      return null;
    } finally {
      clearTimeout(timer);
      clearTimeout(telling);
      if (telling) slow.value = false;
      // Not when it was written in the end: nothing was refused then.
      if (late && !written) why.late = true;
      locks -= late;
    }
  }

  /** The place of the paragraph of `s` in `l`; `current`: with the text the file has. */
  function placeOf(l: DocxPageLayout, s: Session, current: boolean): Place | null {
    // Another text than the session's: the number names another paragraph by now.
    if (current && paragraphTexts(l).get(s.paragraph)?.text !== s.saved) return null;
    return placeIn(l, s.paragraph, s.saved);
  }

  /** Keeps the text typed in `s` and after it, whose write was refused (`w`); false when there is
   * none: the caller goes on as after any refusal. */
  function hold(s: Session, w: Refusal = why, enter?: KeySpot): boolean {
    const cur = session.value ?? s;
    const { root, text, caret, copy } = owedParagraph(cur);
    // An Enter alone is no text, but the letters pressed right behind it (`enter`: where) go into the paragraph
    // it made: a view going away takes them only after this.
    const behind = enter && !!c.leaving() && [...c.untaken].some((k) => /[^\n]/.test(k.text) && k.at?.aim === enter.aim && k.at.moved === enter.moved);
    if (!behind && !worthKeeping(root.saved, text, w.reason)) {
      lacks = w.late && w.reason !== "refused" && lacking(cur) ? w.reason : null;
      return false;
    }
    c.giveUp();
    // A kept text that was sent again has its place already, followed since (`locate`).
    const lost = w.lost && (w.lost.s === root ? w.lost.was : null);
    const was = copy ? null : root.held ? root.held.was : lost !== undefined ? lost : w.layout && placeOf(w.layout, root, w.current);
    // The pages had the file's texts, and another one there: they changed before it was typed.
    const foreign = !root.held && !was && (lost === null || (!!w.layout && w.current && !w.layout.partial));
    if (root !== cur) Object.assign(root, { links: [], fields: undefined, breaks: [] });
    const first = !root.held;
    Object.assign(root, { text, caret, owned: cur.owned, aim: cur.aim, range: null, before: undefined, going: undefined, cut: false, burst: undefined, origin: undefined, made: undefined, via: undefined, joined: undefined });
    if (copy) root.saved = "";
    if (first) taken.keep(root, typedAt(root.saved, text));
    if (!root.held) lastKey = Date.now();
    const { aim, cell } = root.held ?? { aim: cur.aim, cell: was && w.layout ? cellSpot(w.layout, root.paragraph) : undefined };
    root.held = { aim, cell, reason: w.reason, waited: w.waited, known: w.known, base: w.base, was, place: copy || foreign ? { state: "gone" } : null };
    keep(root);
    locate();
    // Someone changed the file while the write waited: whether the places still hold what they did is told by its
    // new pages. The keys pressed so far go by those they were pressed in.
    void c.enqueue(newPages);
    return true;
  }

  /** Asks for the pages of a version that came while a text was still to be written. */
  function newPages() {
    if (o.owed?.() && !c.leaving()) void o.layOut();
  }

  /** A key was refused and leaves no text to keep. */
  function rescue() {
    const lost = lacks;
    giveBack();
    lacks = null;
    if (held()) return;
    // The letters kept then go by the pages they were pressed in.
    if (lost && passedOver(lost)) void c.enqueue(newPages);
    else newPages();
  }

  /** Letters typed elsewhere waited behind an Enter or a join that was not carried out: they are not written without
   * it, or it would be left out unseen. They can be copied (`also`). A refusal at once is told before them. */
  function passedOver(reason: HeldReason): boolean {
    if (c.leaving() || !typedPlaces(c.untaken).some((p) => p.text)) return false;
    c.giveUp();
    const s = loose(reason);
    // The next ⌘Z but those of the letters is that of the key that was not carried out.
    if (s) taken.missed(s, behind, false);
    return true;
  }

  /** The caret is in a paragraph made after a key the file refused: nothing typed there would ever be
   * written. The text is kept; without any, the paragraph the refused key was pressed in takes the
   * caret back, or the page does. */
  function giveBack() {
    const cur = session.value;
    let s: Session | undefined = cur ?? undefined;
    while (s && !c.core.dead(s)) s = cameFrom(s);
    if (!cur || !s || cur.held || hold(cur)) return;
    const { root, text, caret, copy } = owedParagraph(cur);
    c.unwritten.delete(cur);
    const back = !copy && cur.owned && !c.core.dead(root) && root.text === root.saved;
    if (back) Object.assign(root, { owned: true, range: null, caret: Math.min(cpLength(root.text), cpLength(cpSlice(text, 0, caret).replace(/\n/g, ""))) });
    session.value = back ? root : null;
  }

  function keep(s: Session) {
    // Its busy notice is about a text that is kept: the keys behind it go into that.
    refused = null;
    session.value = s;
    c.unwritten.clear();
    c.unwritten.add(s);
    touch();
  }

  /** A text of its own with no paragraph to go to. */
  function holdLoose(text: string, w: Refusal = why, owned = false, of: Pick<Held, "aim" | "cell"> = {}) {
    taken.clear();
    keep({ paragraph: session.value?.paragraph ?? 0, saved: "", text, caret: cpLength(text), range: null, links: [], breaks: [], owned, aim: ed.aims.who(), held: { ...of, reason: w.reason, waited: w.waited, known: w.known, was: null, place: { state: "gone" } } });
  }

  /** An empty kept text for keys whose place is gone; the next ones pressed there go into it too. Null when there
   * is a kept text already, what was typed before them is not written and is kept first, or the view goes away and
   * offers what no paragraph took. */
  function loose(reason: HeldReason): Session | null {
    if (held() || c.leaving()) return null;
    const waited = reason === "busy";
    if (session.value && hold(session.value, { reason, waited, ...sent() })) return null;
    holdLoose("", { reason, waited, known: [], layout: null, current: false }, ed.aims.current(), { aim: ed.aims.who() });
    lastKey = 0;
    loosed++;
    return session.value;
  }

  /** Finds the paragraph of the kept text in the pages shown now. */
  function locate() {
    const s = session.value;
    const h = s?.held;
    const l = o.layout.value;
    if (s && !h) return sure.follow(s);
    if (!s || !h || !l || l === h.seen || l.partial || (h.place?.state === "gone" && !h.seen)) return;
    if (c.core.blocked.has(l.fileVersion)) return;
    // The pages of the version the write was based on came only now.
    if (!h.was && !h.seen && l.fileVersion === h.base) h.was = placeOf(l, s, true);
    if ((h.reason === "conflict" && h.known.includes(l.fileVersion)) || !ed.layoutCurrent()) return;
    h.seen = l;
    // Lines written although the answer was an error: the file has them.
    const lines = h.was && s.text.includes("\n") ? findLines(l, h.was, s.text.split("\n")) : null;
    if (lines === "written") return drop();
    const now = h.was && !lines && findPlace(l, h.was, s.saved);
    if (!now) {
      h.place = { state: "gone" };
      if (h.was) h.was = { ...h.was, unsure: true };
    } else if (now.text === s.saved) {
      s.paragraph = now.paragraph;
      s.story = storyFrom(l, s.paragraph);
      h.was = placeIn(l, s.paragraph, s.saved);
      h.place = { state: "same" };
    } else if (now.text === s.text) return drop(); // The file has the text.
    else h.place = { state: "changed", text: now.text };
    touch();
  }

  /** The kept text goes: written, discarded, or the file has it. */
  function drop() {
    const s = session.value;
    if (!s) return;
    c.unwritten.delete(s);
    session.value = null;
    if (!later().length) return;
    if (later().some((p) => p.text)) return holdLater();
    // Nothing but Enters and deletions that were not carried out.
    behind = [];
    ed.notify("canvas_edit_busy_notice", true);
  }
  function holdLater() {
    const all = later();
    const first = all.find((p) => p.text)!;
    behind = all.filter((p) => p !== first).map((p) => ({ ...p, text: p.typed ?? p.text, origin: p.typed === undefined ? undefined : p.origin }));
    holdLoose(first.text, why, false, { aim: first.at?.aim, cell: first.cell });
  }

  /** The kept text is an ordinary one again, in the paragraph it was found in. */
  function release(s: Session) {
    if (placed(s)) sure.settle(s);
    delete s.held;
  }

  /** After a key in the kept text: taken back altogether, nothing is left to save. Else the user who
   * types on without having seen the bar is told again after a pause, unless a warning shows. */
  function edited(s: Session) {
    if (s.text !== s.saved) {
      const now = Date.now();
      if (now - lastKey > PAUSE_MS && !ed.notice.value?.warn) ed.notify("word_held_title", true);
      lastKey = now;
      return;
    }
    // Letters pressed behind it still come: they stay with it.
    if (!s.saved && s.held?.place?.state === "gone" && [...c.untaken].some((k) => k.text)) return;
    if (s.held?.place?.state !== "same" || later().length) return drop();
    release(s);
    c.unwritten.delete(s);
  }

  /** The page's caret, at the end of what is selected; null: not known. */
  function caretAt(): TakenAt | null {
    const at = c.at();
    return at && at.to !== undefined ? { l: at.l, paragraph: at.paragraph, offset: at.to } : null;
  }

  /** ⌘Z or ⇧⌘Z (`back` false) pressed at `spot` before the text was kept: its step goes, or comes back. A text that is
   * taken back takes the keys still in the queue, which waited as long as it did; without any it is gone. */
  function step(back: boolean, spot: KeySpot) {
    const s = session.value;
    const done = s?.held && taken.go(s, behind, back, spot);
    if (!s || !done) return;
    behind = done.behind;
    if (done.caret !== undefined) c.toCaret(s, done.caret);
    touch();
    void c.enqueue(() => {
      if (session.value !== s || !s.held || worthKeeping(s.saved, s.text, s.held.reason)) return;
      drop();
      newPages();
    });
  }

  /** Whether a kept text is in the way of another action; says so. `saving`: also one that waits to
   * be written since the user pressed Save. */
  function inTheWay(saving = false): boolean {
    if (!held() && !(saving && sending)) return false;
    ed.notify("word_held_first", true);
    return true;
  }

  /** The pages shown are those the kept text's paragraph was found in, unchanged. */
  const placed = (s: Session): boolean => s.held?.place?.state === "same" && s.held.seen === o.layout.value && ed.layoutCurrent();

  /** The version in which the file did not take the texts of several places. */
  let not: string | undefined;
  /** What the paragraphs are to say when all texts are saved; null when that is not certain, or the file refused it. */
  const together = (s: Session): NewText[] | null => (placed(s) && o.layout.value?.fileVersion !== not ? newTexts(o.layout.value, s, later()) : null);

  /** The user saves the text into its paragraph, which the file still has as it was; with those of other places, all
   * in one step or none. */
  function save() {
    const s = session.value;
    if (!s || sending || !placed(s) || ed.readOnly.value || ed.saving.value) return;
    if (later().length && !together(s)) return;
    if (later().length || makesParagraphs(s)) {
      const mine = (sending = { off: false });
      touch();
      return void c.enqueue(() => sendLines(s, mine));
    }
    const mine = (sending = { off: false, s, held: s.held });
    release(s);
    touch();
    void c.core.save().then(() => {
      if (sending === mine) sending = null;
      touch();
    });
  }

  /** Writes a kept text with line breaks, or those of several places. The bar stays until the file has it, and keys typed
   * meanwhile wait for the new paragraphs. */
  function sendLines(s: Session, mine: { off: boolean }): Promise<void> {
    chain(async () => {
      try {
        if (mine.off || session.value !== s || !placed(s)) return;
        const several = later().length > 0;
        const [texts, l] = [several ? together(s) : null, o.layout.value];
        if (several && !texts) return;
        const send: TypingCore["tried"] = (call) => tried(call, () => mine.off);
        const done = await (texts ? writeTexts(c.core, send, l!, texts) : saveLines(c.core, send, s));
        if (mine.off) return;
        if (done === "not") return void (not = l?.fileVersion);
        if (done === "saved") behind = [];
        if (done) drop();
        else hold(s);
      } finally {
        if (sending === mine) sending = null;
        touch();
      }
    });
    return c.core.save();
  }

  function discard() {
    const s = sending?.s ?? session.value;
    const h = s?.held ?? sending?.held;
    // A write on its way cannot be called back: it is answered in a moment.
    if (!s || !h || ed.saving.value) return;
    behind = [];
    if (sending) {
      // A Save that waits for the file ends with it, and so do the keys typed since.
      sending.off = true;
      if (sending.s) {
        c.giveUp();
        c.unwritten.clear();
      } else {
        c.skip();
        c.untaken.clear();
      }
      sending = null;
      wake?.();
    }
    const l = o.layout.value;
    const at = l && h.place?.state === "same" ? caretOfOffset(l, s.paragraph, Math.min(s.caret, cpLength(s.saved)), o.textOf, o.fragmentsOf) : null;
    drop();
    if (at && at !== "missing") o.setCaret(at);
  }

  /** ⌘Z while typed text waits for the file: all of it goes and nothing of it is sent any more. The
   * caret goes back to where it was typed. `late`: a key the queue was at by then left something, too. */
  function takeBack(late = false) {
    const cur = session.value;
    const owed = cur && owedParagraph(cur);
    let root = cur;
    for (let s: Session | undefined | null = cur; s; s = s.joined && !s.joined.done ? s.joined.from : s.made && !s.made.done ? s.made.from : null) root = s;
    const l = o.layout.value;
    const typed = owed && !owed.copy ? typedAt(owed.root.saved, owed.text) : root?.caret;
    const paragraph = root && sure.shownAt(root);
    const text = l && paragraph != null ? paragraphTexts(l).get(paragraph)?.text : undefined;
    const at = l && !cur?.held && paragraph != null && text !== undefined ? caretOfOffset(l, paragraph, Math.min(typed ?? 0, cpLength(text)), o.textOf, o.fragmentsOf) : null;
    if (!late) {
      backs++;
      c.skip();
      c.untaken.clear();
    }
    c.giveUp();
    for (const s of [...c.unwritten, ...(root ? [root] : [])]) s.text = s.saved;
    c.unwritten.clear();
    waits.value = false;
    session.value = null;
    wake?.();
    if (at && at !== "missing") o.setCaret(at);
    // The caret goes along to the new pages.
    newPages();
  }

  // Some actions do not wait (page setup, a header): the notice says that the file is taken.
  watch(ed.notice, (n) => n?.text === "canvas_edit_busy_notice" && ed.readOnly.value && (refused = { moves: ed.aims.moves(), at: Date.now() }), { flush: "sync" });
  /** Keys pressed right behind such an action are refused with it, or they would go where it was to take them
   * from: until the user pauses or puts the caret elsewhere. */
  let pausing: ReturnType<typeof setTimeout> | undefined;
  /** Keys count again: the notice that they do not goes with it. */
  function takeKeys(): false {
    clearTimeout(pausing);
    if (refused && ed.notice.value?.text === "canvas_edit_busy_notice") ed.notice.value = null;
    refused = null;
    return false;
  }
  function refusing(): boolean {
    // The file may be free before the word is typed to its end.
    if (paused()) return !!(refused = { moves: ed.aims.moves(), at: Date.now() });
    if (!refused) return false;
    const now = Date.now();
    if (refused.moves !== ed.aims.moves() || now - refused.at >= PAUSE_MS) return takeKeys();
    refused.at = now;
    ed.notify("canvas_edit_busy_notice", true);
    clearTimeout(pausing);
    pausing = setTimeout(takeKeys, PAUSE_MS);
    return true;
  }

  /** What is typed while another writer has the file: "waiting" for its end, or "paused": it waited
   * too long and is kept, and no more is taken until the file is free. */
  const writer = computed((): "waiting" | "paused" | null => {
    const [h, busy] = [held(), ed.fileBusy.busy.value];
    if (h) return busy && h.reason === "busy" && h.waited ? "paused" : null;
    return slow.value || (busy && waits.value) ? "waiting" : null;
  });
  const paused = () => writer.value === "paused" && !!session.value?.owned;
  watch(
    ed.fileBusy.busy,
    (b) => {
      waits.value = b && c.unwritten.size > 0;
    },
    { flush: "sync" },
  );

  /** The kept text of `s` and those typed behind it at other places. */
  const places = (s: Session, text: string): TypedPlace[] => {
    const { aim, cell } = s.held ?? sending?.held ?? {};
    return [{ text, cell, at: aim && { aim, moved: -1 } }, ...later()].filter((p) => p.text);
  };

  /** What the bar shows (`WordHeldBar`); `several`: texts of several places that can only be copied. */
  const view = computed(() => {
    const s = session.value;
    const h = s?.held ?? sending?.held;
    if (!s || !h) return null;
    const text = s.held ? s.text : owedParagraph(s).text;
    const all = places(s, text);
    const several = later().length > 0 && !(s.held && together(s));
    return { text: joinPlaces(all), lines: all.map((p) => p.text), several, reason: h.reason, place: h.place, sending: !!sending };
  });

  return {
    tried,
    sent,
    sure: sure.now,
    why: () => why,
    /** For the write of `s`: whether the text was discarded since the user pressed Save. */
    off(s: Session) {
      const mine = sending?.s === s ? sending : null;
      return () => !!mine?.off;
    },
    hold,
    holdLoose,
    loose,
    /** Times a text was kept because its place was gone. */
    loosed: () => loosed,
    rescue,
    locate,
    edited,
    /** A key that begins a burst is about to change `s`. */
    began(s: Session) {
      if (s.held) taken.more(s, behind);
      else taken.began(owedParagraph(s, s.text, caretEnd(s)), !lacking(s));
    },
    /** An action behind a kept text is not carried out; `inside`: the caret was in that text. */
    missed(inside = !!session.value?.owned, at?: TakenAt | null) {
      if (held()) taken.missed(session.value!, behind, inside, at);
    },
    /** The action pressed at `spot` was not carried out, and is no undo step. */
    stays: (spot: KeySpot) => taken.stays(spot),
    /** Letters the page does not show were typed right before an action at `spot`. */
    typedAt: (spot: KeySpot) => !!taken.before(spot),
    caretAt,
    step,
    waitedOut: () => waitedOut,
    inTheWay,
    held,
    /** The kept text. */
    kept: () => (held() ? session.value : null),
    /** A refused write waits for the file: keys go on into the text it is about. */
    waiting: () => !!wake,
    /** A key is taken while another writer has the file. */
    wait: () => void (waits.value = ed.fileBusy.busy.value),
    /** Text waits for the end of another writer's run, or for another program. */
    waits: () => writer.value === "waiting" || (locks > 0 && !sending && !held() && c.unwritten.size > 0),
    /** No key goes into the kept text while the run goes on; a click elsewhere ends that. */
    paused,
    takeBack,
    backs: () => backs,
    /** The input queue is at a key pressed after `n` texts were taken back; null: at none. */
    at: (n: number | null) => void (queued = n),
    /** What was typed was taken back since the key being worked off was pressed: it is not carried out any more. */
    tookBack: () => queued !== null && queued !== backs,
    refusing,
    wake: () => wake?.(),
    placed,
    /** Letters typed at other places reached from `aim`. */
    others: (aim: Aim) => behind.filter((k) => k.at?.aim === aim).length,
    /** A key of another place, pressed before the text was kept. */
    also(key: TypedKey) {
      const at = c.at();
      const mine = session.value ? taken.also(session.value, behind, key, caretAt()) : key;
      const first = !!at && !behind.some((k) => sameSpot(k.at, mine.at)) && !c.core.blocked.has(at.l.fileVersion);
      behind.push({ ...mine, cell: at ? cellSpot(at.l, at.paragraph) : undefined, origin: first && c.certain() ? originOf(at.l, at) : undefined });
      touch();
    },
    /** What is owed when the view goes: `text`, not written, and what was typed behind it. */
    later: (text = "") => {
      const s = held() && session.value;
      return joinPlaces(s ? places(s, text) : [{ text }, ...later()].filter((p) => p.text));
    },
    /** The number of `s` may name another paragraph by now. */
    lost: (s: Session) => sure.lost(s) !== undefined,
    shownAt: sure.shownAt,
    /** Keys no paragraph took while the window was to close: with the kept text, or on their own. */
    back(text: string) {
      if (!text) return;
      if (!held()) return holdLoose(text);
      behind.push({ text });
      touch();
    },
    reset() {
      behind = [];
      taken.clear();
      if (sending) sending.off = true;
      sending = null;
    },
    bar: { view, save, discard, writer },
  };
}

export type TypingHeld = ReturnType<typeof typingHeld>;
export type HeldBar = TypingHeld["bar"];
