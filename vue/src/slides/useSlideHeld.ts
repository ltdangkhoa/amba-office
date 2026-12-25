/**
 * Text typed on a slide that was not saved (`useSlideTyping`): it stays open in its box, others wait
 * behind it, and only the user writes it (`save`) or lets it go (`discard`). `view` says what the
 * file has now at its place, so nobody's text is replaced without being shown first.
 */
import { computed, nextTick, ref, type Ref } from "vue";
import type { SlideMap } from "./slideDeckWatch";
import { gather, placeOf, type HeldReason, type HeldText, type HeldView, type TypingJob, type UnsavedText } from "./slideHeld";
import type { SlideTypingOptions, TypingSession } from "./useSlideTyping";

export interface SlideHeldOptions extends Pick<SlideTypingOptions, "edits" | "layout" | "paragraphs" | "current" | "onBegin" | "focusRoot" | "go"> {
  session: Ref<TypingSession | null>;
  input: Ref<HTMLTextAreaElement | null>;
  composing: Ref<boolean>;
  /** Writes are queued or running. */
  writing: Ref<boolean>;
  /** Drops the save that waits for a pause in the typing. */
  stopTimer: () => void;
  pushToInput: () => void;
  enqueue: (job: Omit<TypingJob, "seen">) => void;
}

/** What a write of the session's text, and a text kept of it, say about its place. */
export const placed = (x: TypingSession) => ({ shape: x.shape, cell: x.cell, para: x.para, base: x.held ? x.held.base : x.saved, box: x.box, lineH: x.lineH, gone: x.held?.gone });
const heldText = (x: TypingSession): HeldText => ({ ...placed(x), slide: x.slide, text: x.text, pending: x.pending, reason: x.held?.reason });

export function useSlideHeld(o: SlideHeldOptions) {
  const { session, input, composing } = o;
  /** Texts behind the one that is open. */
  const waiting = ref<HeldText[]>([]);

  /** Keeps `jobs` and the unsaved text of the open box: one in the box, the others behind it. */
  function hold(reason: HeldReason, jobs: TypingJob[]) {
    o.stopTimer();
    const x = session.value;
    const writes: UnsavedText[] = jobs.map((j) => ({ slide: j.slide - 1, shape: j.shape, cell: j.cell, para: j.para, text: j.text, base: j.base, pending: j.create, box: j.box, lineH: j.lineH, gone: j.gone, reason: j.reason, join: j.join }));
    // The box of a running composition is not touched: its text stays apart.
    const apart = !!x && composing.value;
    const texts = [...(apart ? [heldText(x)] : []), ...gather(x && !apart ? [...writes, { ...heldText(x), open: { from: x.from, to: x.to } }] : writes)];
    let at = apart ? 0 : texts.findIndex((h) => h.open);
    if (x && !x.held && !apart && x.text === x.saved && texts[at]?.alone) {
      // Nothing was typed in the open box, and it has no part in what is kept.
      texts.splice(at, 1);
      at = -1;
    }
    if (at >= 0 && x) {
      const h = texts.splice(at, 1)[0];
      const grew = h.text !== x.text;
      Object.assign(x, { ...h.open, para: h.para, text: h.text, saved: h.base ?? "", pending: h.pending, box: h.box, lineH: h.lineH, held: { reason: h.reason ?? reason, base: h.base, gone: h.gone } });
      if (grew) o.pushToInput();
    } else {
      session.value = null;
      input.value?.blur();
    }
    waiting.value.push(...texts.map((h) => ({ ...h, reason: h.reason ?? reason })));
    if (!session.value) openNext(reason);
    dropDone();
  }

  /** Opens the box of the next text, without taking the keyboard. */
  function openNext(reason?: HeldReason) {
    const h = waiting.value.shift();
    if (!h) return;
    const n = Array.from(h.text).length;
    composing.value = false;
    session.value = { slide: h.slide, shape: h.shape, cell: h.cell, para: h.para, saved: h.base ?? "", text: h.text, from: n, to: n, box: h.box, lineH: h.lineH, version: o.layout()?.fileVersion ?? "", pending: h.pending, held: { reason: h.reason ?? reason ?? "conflict", base: h.base, gone: h.gone } };
    o.onBegin();
    if (!reason && h.slide !== o.current()) o.go?.(h.slide);
    void nextTick().then(() => {
      if (input.value && session.value?.held) input.value.value = session.value.text;
    });
  }

  /** The text that is open: its place in the shown deck, and how many wait behind it. */
  const view = computed<HeldView | null>(() => {
    const x = session.value;
    const l = o.layout();
    if (!x?.held) return null;
    return { slide: x.slide, text: x.text, reason: x.held.reason, place: l ? placeOf(heldText(x), l, o.paragraphs()) : null, more: waiting.value.length, busy: o.writing.value || o.edits.saving.value };
  });

  /** The file turns out to have the text: nothing is left to ask. */
  function dropDone() {
    while (!composing.value && view.value?.place?.state === "done") {
      session.value = null;
      openNext();
    }
  }

  /** The user saves the text over what `view` shows. */
  function save() {
    const x = session.value;
    const v = view.value;
    if (!x?.held || !v || v.busy || !v.place || v.place.state === "gone") return;
    composing.value = false;
    const text = x.text.replace(/\r\n?/g, "\n");
    session.value = null;
    o.enqueue({ ...placed(x), slide: x.slide + 1, base: v.place.text, text, create: x.pending });
    o.focusRoot();
  }

  function discard() {
    if (!session.value?.held) return;
    session.value = null;
    composing.value = false;
    openNext();
    o.focusRoot();
  }

  /** A held text comes first: nothing else is typed until it is saved or discarded. */
  function blocked(): boolean {
    if (!session.value?.held && !waiting.value.length) return false;
    o.edits.notify("slides_held_first", true);
    return true;
  }

  /** Slides came, went or moved: what is not saved goes with its own. */
  function follow(to: SlideMap, jobs: TypingJob[]) {
    for (const h of waiting.value) {
      const slide = to(h.slide);
      if (slide === null) h.gone = true;
      else h.slide = slide;
    }
    for (const j of jobs) {
      const slide = to(j.slide - 1);
      if (slide === null) j.gone = true;
      else j.slide = slide + 1;
    }
    const x = session.value;
    if (!x?.held) return;
    const slide = to(x.slide);
    if (slide === null) x.held.gone = true;
    else x.slide = slide;
  }

  return { waiting, hold, openNext, view, dropDone, save, discard, blocked, follow };
}
