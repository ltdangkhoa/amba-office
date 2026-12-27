/**
 * The keys that change the text in the Word page view (`useWordTyping`): letters, Backspace and Delete, Enter.
 * Each waits for its turn in the input queue and then changes the session it goes to (`target`).
 */
import type { Aim } from "./caretAim";
import { cpLength, cpSlice, deleteSpan, writableText, type DeleteKind } from "./typingModel";
import { burstFor, joinBurst, sealedBurst, type Burst } from "./typingBurst";
import type { WordEditStep } from "./wordEditStep";
import type { KeySpot, TypedKey } from "./typedKeys";
import type { typingAim } from "./typingAim";
import type { typingClose } from "./typingClose";
import type { TypingHeld } from "./typingHeld";
import { sessionAddress } from "./typingSure";
import { typingItem } from "./typingItem";
import type { typingJoins } from "./typingJoin";
import { afterEnter, type TypingSeen } from "./typingSeen";
import { enterFormat, type TakenFormat } from "./typedFormat";
import type { TypedFormat } from "./typingOptions";
import type { PendingSplit, Session, SplitMark, TypingCore } from "./typingSession";
import { caretPlaces } from "./textChange";

export interface TypingInputOptions {
  core: TypingCore;
  end: Pick<ReturnType<typeof typingClose>, "unwritten" | "untaken" | "leaving">;
  held: TypingHeld;
  aiming: ReturnType<typeof typingAim>;
  seen: TypingSeen;
  joins: ReturnType<typeof typingJoins>;
  /** Whether what is typed now has a place. */
  aimed: () => boolean;
  writable: () => boolean;
  enqueue: (job: () => Promise<unknown> | unknown, aim?: Aim) => Promise<unknown>;
  /** The session for a key, with a selection across paragraphs already removed (`cut`); null: the key is not
   * carried out, nor are those behind it (`TypingCore.halt`). `aimed`: text that had a place when it was typed. */
  target: (aimed?: boolean) => Promise<{ s: Session; cut: boolean } | null>;
  /** Changes the text of a session; false when that is refused, which is said. */
  edit: (s: Session, a: number, b: number, insert: string) => boolean;
  leave: () => Promise<boolean>;
  save: (upto?: string) => Promise<void>;
  /** The text is written with something else: not on its own after the pause. */
  unschedule: () => void;
  write: (s: Session, burst: Burst) => Promise<void>;
  /** Writes the text and the format that waits for it (`formatAt`); false: the text could not be written. */
  formatted: () => Promise<boolean>;
  /** Runs an action at its place; its write waits for a busy file. */
  act: (job: () => Promise<unknown>) => Promise<unknown>;
  /** Puts the caret on the page, where `change` then waits for text; false: the page did not come. */
  carried: (change: TypedFormat["change"]) => Promise<boolean>;
  /** How often a caret key took the caret elsewhere, and how many texts were kept because their write was refused. */
  moved: () => number;
  givenUp: () => number;
  /** Whether keys wait behind the one that is worked off. */
  more: () => boolean;
}

export function typingInput(c: TypingInputOptions) {
  const { o, ed, session, blocked, pending: st, touch, dead, settle, chain, halt } = c.core;
  const { held, aiming, seen, joins, aimed, writable, enqueue, target, edit, leave, save, write, end } = c;
  const { unwritten, untaken } = end;

  const spot = (aim: Aim = ed.aims.now()): KeySpot => ({ aim, moved: c.moved() });

  /** `key` waits for its turn in the queue; the function returned ends that. One that no paragraph took (the
   * reason shows) is kept: with the text before it, if that was refused, or for a view that goes away. */
  function waiting(key: TypedKey) {
    untaken.add(key);
    const [before, loose] = [c.givenUp(), held.loosed()];
    return (taken: boolean) => {
      const kept = !taken && (before !== c.givenUp() || loose !== held.loosed()) && !!held.held();
      if (kept) held.also(key);
      if (taken || kept || !end.leaving()) untaken.delete(key);
    };
  }

  /** Types `raw` at the caret, or where it was composed (`from`); `own`: as an undo step of its own (a one-line paste);
   * `unless`: see `typingMoves`. */
  function insert(typed: string, own = false, from?: Aim, unless?: () => Promise<boolean>) {
    const raw = writableText(typed);
    if (!raw) return;
    const key: TypedKey = { text: raw, at: spot(from), time: Date.now() };
    if (end.leaving()) untaken.add(key);
    if (!writable()) return;
    const waits = waiting(key);
    const at = Date.now();
    const placed = aimed();
    void enqueue(async () => {
      if (unless && (await unless())) return waits(true);
      const t = await target(placed);
      if (!t) return waits(false);
      if (own && !t.s.held) void save(t.s.text);
      burst(t.s, at, own);
      const [a, b] = t.s.range ?? [t.s.caret, t.s.caret];
      const taken = edit(t.s, a, b, raw);
      waits(taken || !end.leaving());
      // Typed over a selection whose removal was refused by now.
      t.s.composing = false;
      if (taken && t.s.joined?.failed && !t.s.held) held.hold(t.s);
      if (taken && t.cut) t.s.typedOver = true;
      if (own) void save();
    }, from);
  }

  /** A key pressed `at` changes `s`: with it an undo step begins, or it goes on; `own`: it is one of its own. */
  function burst(s: Session, at: number, own = false) {
    const was = s.burst;
    s.burst = own ? sealedBurst() : burstFor(was, at);
    if (s.burst !== was) held.began(s);
    return s.burst;
  }

  const items = typingItem(c.core, held);

  /** The list's turn for Enter on an empty item or Backspace at an item's start, pressed at `at`: the text
   * is written and the caret put on the page, then the list is asked (`known`: it is an item). "handled": it took
   * the key; a session: it did not (a paragraph outside a list), the key goes on there; null: the
   * file could not be reached, and letters pressed behind the key are kept to copy. */
  async function listFirst(kind: "enter" | "backspace", at: KeySpot, known: boolean): Promise<Session | "handled" | null> {
    if (!(await leave())) return null;
    session.value = null;
    let taken: boolean | null | undefined = false;
    await c.act(async () => (taken = await o.listKey?.(kind, (call) => call(), known)));
    if (taken === null) return (halt(true), null);
    if (taken) return (items.end(at), "handled");
    const next = (await target())?.s ?? null;
    if (next) next.item = items.none();
    return next;
  }

  function remove(dir: 1 | -1, kind: DeleteKind, copied?: Promise<boolean>) {
    const key: TypedKey = { text: "", at: spot(), takes: { dir, kind }, time: Date.now() };
    if (end.leaving() && !copied) untaken.add(key);
    if (!writable()) return;
    const waits = copied ? () => {} : waiting(key);
    const [at, saw] = [Date.now(), o.layout.value];
    void enqueue(async () => {
      if (copied && !(await copied)) return aiming.notCopied(c.more());
      const t = await target();
      waits(!!t);
      // A cut is no key that is kept.
      if (!t && copied) held.missed();
      if (!t || t.cut) return;
      let { s } = t;
      burst(s, at);
      if (s.range && s.range[0] !== s.range[1]) return edit(s, s.range[0], s.range[1], "");
      if (copied) return (halt(), ed.notify("canvas_edit_conflict", true));
      const span = deleteSpan(s, dir, kind);
      if (s.held) return span && edit(s, ...span, "");
      s.saw = saw;
      if (!seen.may(s, dir, span, kind)) return;
      // Backspace at a list item's start removes its marker first.
      const told = dir < 0 && s.caret === 0 && items.listed(s, key.at!);
      const item = told instanceof Promise ? await told : told;
      if (item === null) return halt(true);
      if (item) {
        const next = await listFirst("backspace", key.at!, item === true);
        if (!next) return halt();
        if (next === "handled") return;
        s = Object.assign(next, { saw });
      }
      // Backspace right after a break, Delete right before it: the break goes; not
      // for the Backspace of a caret an edit left before it.
      if (s.breaks.includes(s.caret) && !(dir < 0 && s.before === s.caret)) return joins.breakAt(s);
      if (span) return edit(s, ...span, "");
      if (joins.edge(s, dir)) return;
      await joins.joinAfterSave(s, dir);
    });
  }

  /** The format that waits at the caret of `s`: for text typed next, or behind text (`len`) that does not have it yet. */
  function formatAt(s: Session): TypedFormat | null {
    const w = o.typedFormat?.();
    return w && !s.held && w.paragraph === s.paragraph && s.caret >= w.at && s.caret <= w.at + w.len ? w : null;
  }

  /** Enter: the new paragraph takes keys at once; the file is split beside the queue, after
   * the text before it is written. A new paragraph is like the text before it in the file: a format
   * that waits for that text is written between the two, and one no text was typed under waits in the new paragraph. */
  function enter() {
    const key: TypedKey = { text: "\n", at: spot(), time: Date.now() };
    if (end.leaving()) untaken.add(key);
    if (!writable()) return;
    const waits = waiting(key);
    const keyAt = Date.now();
    void enqueue(async () => {
      const t = await target();
      if (t) burst(t.s, keyAt);
      const [from, to] = (!t?.s.held && t?.s.range) || [0, 0];
      // What is selected goes first: writing the format leaves a caret.
      const gone = !t || from === to || edit(t.s, from, to, "");
      waits(!!t);
      if (!t || !gone) return;
      let { s } = t;
      if (s.held) return edit(s, ...(s.range ?? [s.caret, s.caret]), "\n");
      // Enter on an empty list item ends the list instead of adding an item.
      const told = !s.text && items.listed(s, key.at!);
      const item = told instanceof Promise ? await told : told;
      if (item === null) return halt(true);
      if (item) {
        const next = await listFirst("enter", key.at!, item === true);
        if (!next) return halt();
        if (next === "handled") return;
        s = next;
      }
      const at = s.caret;
      const waiter = formatAt(s);
      if ((s.fields ?? []).some(([fs, fe]) => at > fs && at < fe)) return (halt(), ed.notify("word_edit_refused_field", true));
      const text = s.text;
      const typing = burst(s, keyAt);
      // Text typed before the Enter is written with the split, one edit; text typed over
      // a cut selection keeps its own undo step, and so does text that gets a format.
      const taken = waiter?.len ? o.takeFormat?.() : null;
      if (s.typedOver || taken) void save();
      else c.unschedule();
      const split = st.split;
      const pending: PendingSplit = split && s.origin === split ? split : { paragraph: s.paragraph, head: "", waiting: 0 };
      // The file moves a break right at the caret to the new paragraph.
      const made: SplitMark = { head: pending.head, failed: false, from: s, part: cpSlice(text, 0, at), prev: s.made, links: s.links.filter(([hs]) => hs < at).map(([hs, he]): [number, number] => [hs, Math.min(he, at)]), breaks: s.breaks.filter((k) => k < at) };
      if (taken) made.format = enterFormat(taken, text, at);
      pending.head += cpSlice(text, 0, at) + "\n";
      pending.waiting++;
      st.split = pending;
      const { owned, aim } = s;
      s.owned = false;
      // A link the Enter cuts becomes two (the file splits it the same way).
      const links = s.links.filter(([, he]) => he > at).map(([x, y]): [number, number] => [Math.max(x, at) - at, y - at]);
      const fields = (s.fields ?? []).filter(([fs]) => fs >= at).map(([x, y]): [number, number] => [x - at, y - at]);
      const breaks = s.breaks.filter((k) => k >= at).map((k) => k - at);
      const second = cpSlice(text, at, cpLength(text));
      session.value = { paragraph: s.paragraph + 1, saved: second, text: second, caret: 0, range: null, links, fields, breaks, owned, aim, item: s.item, origin: pending, made, burst: typing, story: s.story, seen: afterEnter(s.seen, cpSlice(text, 0, at)) };
      if (taken) chain(() => writeFormat(s, made, text, taken));
      chain(() => writeSplit(s, pending, made, text, at, typing, key.at));
      if (waiter && !waiter.len && !(await c.carried(waiter.change))) halt();
    });
  }

  /** Writes the format of the text before an Enter, which is written. The file does not take such a format: the
   * reason shows, and the split goes on without it. Any other refusal is the split's too: it would come after
   * another writer's change, or leave the format out unseen. */
  async function writeFormat(s: Session, made: SplitMark, text: string, format: TakenFormat) {
    if (dead(s)) return;
    // The text itself was refused: the split writes it, or says why not.
    const res = s.saved === text && (await held.tried(() => format.write(s.paragraph, text, sessionAddress(s)), undefined, s));
    if (res) return;
    made.format = undefined;
    made.stopped = s.saved === text && held.why().reason !== "refused";
    touch();
  }

  /** Writes one Enter's split. Refused: the paragraph it was pressed in takes the caret back, or
   * the text typed after it is kept with it (`typingHeld`). */
  async function writeSplit(s: Session, pending: PendingSplit, made: SplitMark, text: string, at: number, burst: Burst, from?: KeySpot) {
    // Writes before the mark land first, in order; text still unwritten goes with the split.
    const before = [o.layout.value?.fileVersion ?? "", ...ed.ownVersions()];
    const gone = dead(s);
    const saved = s.saved;
    const typed = saved === text ? undefined : { text, ...(caretPlaces(saved, text, at) ? { caret: at } : {}) };
    const res = gone || made.stopped ? null : await held.tried(() => ed.writeSplit(s.paragraph, saved, at, typed, sessionAddress(s)), undefined, s);
    pending.waiting--;
    if (res) {
      made.done = true;
      if (typed) s.saved = text;
      if (s.text === s.saved) unwritten.delete(s);
      [...before, ...ed.ownVersions()].forEach((v) => v !== res.fileVersion && blocked.add(v));
      const step: WordEditStep = { kind: "split", paragraph: s.paragraph, at, first: res.first, second: res.second, ...(typed ? { before: saved } : {}), revision: res.revisionId };
      ed.push(step, joinBurst(burst, step));
    } else {
      made.failed = true;
      // The pages of the writes before it were left to this one.
      if (!gone) void ed.relayout();
      const why = held.why();
      if (!gone && why.reason !== "refused" && held.hold(s, why, from)) return;
      // The split was refused: the typed text is still written on its own.
      if (typed && !gone) await write(s, burst);
      if (held.held() || (!gone && held.hold(s, why))) return;
      if (!gone) {
        pending.head = made.head;
        const cur = session.value;
        if (cur?.origin === pending) {
          Object.assign(s, { owned: cur.owned, aim: cur.aim, left: cur.left, caret: at, range: null });
          // Its own text not written either: the file's text stays.
          session.value = s.saved === text ? s : null;
        }
      }
      held.rescue();
    }
    if (st.split === pending && !pending.waiting && !pending.head) st.split = null;
    touch();
    settle();
  }

  return { spot, insert, remove, enter, forget: items.forget };
}
