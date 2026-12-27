/**
 * The user's speaker notes while they are typed: saved 400 ms after the last key, on blur and
 * when another slide is shown, never in the middle of an IME composition, one undo step per save.
 *
 * Notes that could not be saved, or that were typed while someone else changed the file, are held as
 * text typed on a slide is (`useSlideHeld`): they stay with their slide, `held` says what the file
 * has now at their place, and only the user writes them (`saveHeld`) or lets them go
 * (`discardHeld`). A closed viewer or window writes the last text and offers what is held.
 */
import { computed, onBeforeUnmount, ref, watch } from "vue";
import type { OwedText } from "../document/host";
import type { SlidePort } from "./port";
import type { PptxSlideLayout, SlideTextError } from "./types";
import { reasonOf, type HeldPlace, type HeldReason, type HeldView } from "./slideHeld";
import { watchDeck } from "./slideDeckWatch";
import type { useSlideEdits } from "./useSlideEdits";

const SAVE_IDLE_MS = 400;
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** The notes of one 0-based slide as typed. */
export interface Note {
  id: number;
  slide: number;
  text: string;
  /** What the file had when the typing began, or what was written last. */
  base: string;
  /** Not saved: they wait for the user. */
  held?: HeldReason;
  /** The slide is not in the file any more. */
  gone?: boolean;
  /** How many writes of it have not ended, and the text of the last one. */
  writing: number;
  asked?: string;
  /** That write, while it waits for its turn; `turn`: which of all edits it is (`useSlideEdits.asked`). */
  next?: { text: string; turn?: number };
}

export interface SlideNotesOptions {
  edits: ReturnType<typeof useSlideEdits>;
  port: Pick<SlidePort, "file" | "closing">;
  layout: () => PptxSlideLayout | null;
  /** 0-based slide shown. */
  current: () => number;
  /** Writes the notes of a slide; true when written, else `failed` was called. */
  save: (slide: number, text: () => string, failed: (e: SlideTextError) => void) => Promise<boolean>;
}

/** The deck gives notes without the blanks around them. */
const same = (a: string, b: string) => a.trim() === b.trim();
const dirty = (n: Note) => n.text !== n.base;
/** Some of it was not asked for yet. */
const waits = (n: Note) => !n.held && (n.writing ? n.text !== n.asked : dirty(n));
/** The file does not have all of it, as far as is known. */
const unsaved = (n: Note) => !!n.held || !!n.writing || dirty(n);

export function useSlideNotes(o: SlideNotesOptions) {
  let ids = 0;
  const inDeck = (slide: number) => o.layout()?.slides[slide]?.notes ?? "";
  const fresh = (): Note => ({ id: ++ids, slide: o.current(), text: inDeck(o.current()), base: inDeck(o.current()), writing: 0 });
  /** The notes in the pane, and those of other slides that are not in the file yet. */
  const open = ref<Note>(fresh());
  const others = ref<Note[]>([]);
  const all = () => [open.value, ...others.value];
  let composing = false;
  let timer: ReturnType<typeof setTimeout> | null = null;
  /** How often someone else's version of the deck was shown: notes typed before never go over it unasked. */
  let changes = 0;
  /** Set while the view goes away: its last writes run (`finish`). */
  let leaving: Promise<void> | null = null;

  function stopTimer() {
    if (timer) clearTimeout(timer);
    timer = null;
  }

  // ─── Writes ───
  async function write(n: Note) {
    n.asked = n.text;
    // Nothing was asked for since the last write of it, which waits: it takes the new text.
    if (n.next && n.next.turn === o.edits.asked()) return void (n.next.text = n.text);
    const seen = changes;
    const mine: NonNullable<Note["next"]> = { text: n.text };
    n.next = mine;
    const begun = () => {
      if (n.next?.turn === mine.turn) n.next = undefined;
      return mine.text;
    };
    let error: SlideTextError | null = null;
    n.writing++;
    const saved = !n.gone && o.save(n.slide, begun, (e) => (error = e));
    // Not begun at once: it waits.
    if (n.next) n.next.turn = mine.turn = o.edits.asked();
    const ok = await saved;
    begun();
    n.writing--;
    // Someone else's version is shown since: the notes were not written over that.
    const late = seen !== changes || !!n.gone;
    if (ok) n.base = mine.text;
    if (!ok) n.held = reasonOf(error, late);
    else n.held = seen !== changes && dirty(n) ? "conflict" : undefined;
    if (n.writing) return; // a later text of it is on its way
    dropDone(n);
    if (n !== open.value) {
      if (!unsaved(n)) others.value = others.value.filter((x) => x !== n);
      else if (!n.held) void write(n);
    } else if (!n.held && dirty(n)) {
      if (leaving) void write(n);
      else schedule();
    } else if (!n.held && seen !== changes) n.text = n.base = inDeck(n.slide);
  }

  function flush() {
    stopTimer();
    const n = open.value;
    if (composing || !o.edits.editable.value || !waits(n)) return;
    void write(n);
  }

  function schedule() {
    stopTimer();
    if (!composing && !open.value.held) timer = setTimeout(flush, SAVE_IDLE_MS);
  }

  // ─── The pane ───
  function onInput(text: string) {
    open.value.text = text;
    schedule();
  }
  function onCompositionStart() {
    composing = true;
    stopTimer();
  }
  function onCompositionEnd() {
    composing = false;
    schedule();
  }
  /** The pane goes away: what was typed is written, a composition as it stands. */
  function onHide() {
    composing = false;
    flush();
  }

  /** Shows the notes of the current slide; those that were shown are written first, or wait. */
  function show() {
    const n = open.value;
    const slide = o.current();
    if (n.slide === slide && !n.gone) return;
    stopTimer();
    composing = false;
    const back = others.value.find((x) => x.slide === slide && !x.gone);
    others.value = others.value.filter((x) => x !== back);
    if (unsaved(n)) others.value.push(n);
    open.value = back ?? fresh();
    if (waits(n)) void write(n);
  }
  watch(o.current, show);

  // The deck's notes changed (an undo, another writer): adopted unless the user has typed on.
  watch(
    () => (o.layout() ? inDeck(o.current()) : null),
    (now) => {
      const n = open.value;
      if (now === null || n.slide !== o.current() || n.held || n.writing || same(now, n.base)) return;
      if (!dirty(n)) n.text = now;
      n.base = now;
    },
  );
  watch(
    () => o.edits.readOnly.value,
    (ro) => {
      if (ro) flush();
    },
  );

  const deck = watchDeck(o, (to, foreign) => {
    if (foreign) changes++;
    for (const n of all().filter(unsaved)) {
      const slide = n.gone ? null : to(n.slide);
      if (slide === null) n.gone = true;
      else n.slide = slide;
      if (!n.writing && (foreign || n.gone)) n.held ??= "conflict";
      dropDone(n);
    }
    others.value = others.value.filter(unsaved);
    show();
  });

  // ─── Notes that were not saved ───
  function placeOf(n: Note): HeldPlace | null {
    const l = o.layout();
    if (!l) return null;
    if (n.gone || !l.slides[n.slide]) return { state: "gone" };
    const text = inDeck(n.slide);
    return { state: same(text, n.text) ? "done" : same(text, n.base) ? "same" : "changed", text };
  }

  /** The file turns out to have the notes: nothing is left to ask. */
  function dropDone(n: Note) {
    if (!n.held || n.writing || (composing && n === open.value) || placeOf(n)?.state !== "done") return;
    n.held = undefined;
    n.base = n.text;
  }

  /** The held notes the bar is about: the shown slide's, else the oldest. */
  const asked = computed(() => (open.value.held ? open.value : (others.value.find((n) => n.held) ?? null)));
  const held = computed<HeldView | null>(() => {
    const n = asked.value;
    if (!n?.held) return null;
    return { slide: n.slide, text: n.text, reason: n.held, place: placeOf(n), more: all().filter((x) => x.held).length - 1, busy: !!n.writing || o.edits.saving.value };
  });

  /** The user saves the notes over what `held` shows. */
  function saveHeld() {
    const n = asked.value;
    const v = held.value;
    if (!n || !v || v.busy || !v.place || v.place.state === "gone") return;
    n.base = v.place.text;
    void write(n);
  }

  function discardHeld() {
    const n = asked.value;
    if (!n || n.writing) return;
    n.held = undefined;
    n.text = n.base = inDeck(n.slide);
    others.value = others.value.filter((x) => x !== n);
  }

  // ─── The end of the view ───
  /** The notes the file does not have; `emptied` names the slides whose notes were to go. */
  function owed(): (OwedText & { emptied?: number[] }) | null {
    const list = all().filter(unsaved);
    const typed = list.filter((n) => n.text.trim());
    const emptied = list.filter((n) => !n.text.trim() && n.base.trim() && !n.gone).map((n) => n.slide + 1);
    const first = typed.length ? typed[0].slide + 1 : emptied[0];
    return first ? { place: `notes=${first}`, text: typed.map((n) => n.text).join("\n"), ...(emptied.length ? { emptied } : {}) } : null;
  }

  async function drain() {
    do await sleep(10);
    // Locked meanwhile: what is not written is owed.
    while (all().some((n) => n.writing || (!n.held && dirty(n) && o.edits.editable.value)));
  }

  function reset() {
    stopTimer();
    composing = false;
    others.value = [];
    open.value = fresh();
  }

  /** As `useSlideTyping.finish`: the last text is written, held notes are kept for the user. Null
   * when nothing is owed. */
  function finish(window = false): Promise<void> | null {
    if (leaving) return leaving;
    onHide();
    if (!all().some(unsaved)) return null;
    leaving = o.port.closing.lastWrites({ run: drain, owed }, window).then(() => {
      leaving = null;
      // The notice has the text now; a window that stays after all keeps its notes.
      if (!window) reset();
    });
    return leaving;
  }
  watch(
    () => o.port.file.key(),
    () => {
      reset();
      deck.forget();
    },
  );
  o.port.closing.onWindowClose(() => finish(true));
  onBeforeUnmount(() => void finish());

  return { open, held, unsaved: computed(() => all().some(unsaved)), saveHeld, discardHeld, onInput, onCompositionStart, onCompositionEnd, onBlur: flush, onHide, finish, flush, leaving: () => leaving };
}

type Closing = Parameters<SlidePort["closing"]["typedBy"]>[0];

/** Two places to type in one view: it goes once the last writes of both are done. */
export function together(a: Closing, b: Closing): Closing {
  const both = (x: Promise<void> | null, y: Promise<void> | null) => (x && y ? Promise.all([x, y]).then(() => undefined) : (x ?? y));
  return { finish: () => both(a.finish(), b.finish()), leaving: () => both(a.leaving(), b.leaving()) };
}
