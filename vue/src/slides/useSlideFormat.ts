/**
 * The format bar of a slide being typed in. While `useSlideTyping` has a
 * session, a compact bar floats above the shape (below it when the shape touches the top of the
 * slide): bold, italic, underline, strike, size, colour, font, alignment, bullets and level.
 *
 * The readout (`slide_format_readout`) follows the caret or selection and the file; buttons show
 * it (mixed reads as off). A control writes `slide_format_text` over the selection after the
 * typed text was saved, as one undo step of the slide view (`edits.runObject`); the readout is
 * patched at once and read again from the file. A character format at a caret formats the word
 * the caret is inside; at a word's edge or in white space it is kept as a pending format
 * (amba-office-vue's `pendingFormat`) that the next typed text gets and a caret move drops. Text typed
 * under it keeps it when the caret, the session or the view leaves before it is written. Paragraph
 * controls (alignment, bullets, level) always take the paragraph. The bar and ⌘B ⌘I ⌘U ⌘] ⌘[
 * keep the keyboard in the typing textarea.
 */
import { computed, onBeforeUnmount, ref, watch } from "vue";
import type { SlideTextKey } from "./slideMessages";
import type { PptxSlideLayout, SlideFormatChange, SlideFormatReadout } from "./types";
import type { SlidePort } from "./port";
import { caretWord, modKey, pendingAfterMove, pendingWith, type PendingFormat } from "../format-bar";
import { numbersOf } from "amba-office-render";
import { withShownSizes } from "../lib/shownSizes";
import { patched, RUN_IDS, slideAction, slideControls, slideKey } from "./slideFormatAdapter";
import type { useSlideEdits } from "./useSlideEdits";
import { sameBody } from "./slideTyping";
import type { SlideParagraph } from "./slideText";
import type { TypingSession, useSlideTyping } from "./useSlideTyping";

/** Height reserved for the bar above the shape, CSS px. */
const BAR_H = 34;
/** Its width until it is drawn. */
const BAR_W = 360;
const GAP = 6;
/** Wait after the caret moves before the readout is read. */
const READ_IDLE_MS = 120;
/** Idle time after text typed under a pending format before the format is written. */
const PENDING_COMMIT_MS = 450;
/** Controls that carry their own value: they do not need the readout to decide. */
const VALUE_IDS = new Set(["font", "size", "fontColor"]);

export interface SlideFormatOptions {
  edits: ReturnType<typeof useSlideEdits>;
  typing: ReturnType<typeof useSlideTyping>;
  port: Pick<SlidePort, "host" | "locale">;
  layout: () => PptxSlideLayout | null;
  paragraphs: () => SlideParagraph[];
  current: () => number;
  /** CSS px per point of the main slide. */
  scale: () => number;
  slideEl: () => HTMLElement | null;
  t: (key: SlideTextKey, params?: Record<string, string | number>) => string;
}

export function useSlideFormat(o: SlideFormatOptions) {
  const readout = ref<SlideFormatReadout | null>(null);
  const barEl = ref<HTMLElement | null>(null);
  /** Bumped by scroll and resize so the position is computed again. */
  const tick = ref(0);
  let timer: ReturnType<typeof setTimeout> | null = null;
  let reading = 0;
  /** The format the next typed text gets (a caret at a word's edge); null when none. */
  const pending = ref<PendingFormat<SlideFormatChange> | null>(null);
  let commitTimer: ReturnType<typeof setTimeout> | null = null;
  /** The session's paragraph key and text as the pending format last saw them. */
  let seen = { key: "", text: "" };
  /** Where text was typed under the pending format, and that text: the session may be elsewhere by the
   * time the format is written. */
  type Typed = Pick<TypingSession, "para" | "cell" | "text"> & { x: TypingSession };
  let typed: Typed | null = null;
  const placeIn = (x: TypingSession): Typed => ({ x, para: x.para, cell: x.cell, text: x.text });
  /** Formats asked for that are not written yet. */
  const running = new Set<Promise<void>>();
  function track(job: Promise<void>): Promise<void> {
    running.add(job);
    return job.finally(() => running.delete(job));
  }
  /** The format of typed text asked for last. */
  let committed: Promise<void> = Promise.resolve();

  // A text that was not saved cannot be formatted: the file does not have it.
  const visible = computed(() => !!o.typing.session.value && !o.typing.session.value.held && o.edits.editable.value && o.typing.session.value.slide === o.current());
  const controls = computed(() => withShownSizes(slideControls(readout.value, o.t, modKey()), numbersOf(o.port.locale()).decimal));

  /** The selection of the session, ordered, code points. */
  const rangeOf = (x: TypingSession): [number, number] => [Math.min(x.from, x.to), Math.max(x.from, x.to)];

  async function read(x = o.typing.session.value) {
    const host = o.port.host();
    const r = x ? rangeOf(x) : null;
    if (!x || !host || !r) return;
    const mine = ++reading;
    try {
      const f = await host.textFormat(x.slide + 1, x.shape, x.para, r[0], r[1], x.cell);
      if (mine === reading && x) readout.value = pending.value ? patched(f, pending.value.change) : f;
    } catch {
      // The paragraph is not readable (a field, a table): the bar shows its last state.
    }
  }

  function readSoon() {
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => void read(), READ_IDLE_MS);
  }

  watch(
    () => {
      const x = o.typing.session.value;
      return x ? [x.slide, x.shape, x.para, x.from, x.to, o.layout()?.fileVersion].join(":") : "";
    },
    (k) => {
      if (k) readSoon();
      else readout.value = null;
    },
  );

  const paraKey = (x: { slide: number; shape: number; cell: [number, number] | null; para: number }) => `${x.slide}:${x.shape}${x.cell ? `:${x.cell[0]}.${x.cell[1]}` : ""}:${x.para}`;
  const cpLen = (t: string) => Array.from(t).length;

  /** The session changed: typing where the pending format waits extends it, moving the caret
   * away drops it. */
  watch(
    () => {
      const x = o.typing.session.value;
      return x ? [paraKey(x), x.text, x.from, x.to].join("|") : "";
    },
    () => {
      const x = o.typing.session.value;
      const p = pending.value;
      if (!x) {
        pending.value = null;
        writeTyped(p);
        seen = { key: "", text: "" };
        return;
      }
      const key = paraKey(x);
      const before = seen;
      seen = { key, text: x.text };
      if (!p) return;
      if (before.key !== key || before.text === x.text) {
        // Not typing: a caret that left the place the format waits drops it (once text was typed,
        // the caret is at the end of that text, which `pendingAfterMove` allows).
        pending.value = x.from === x.to ? pendingAfterMove(p, key, x.from) : null;
        if (!pending.value) writeTyped(p);
        return;
      }
      const next = x.from === x.to ? edited(p, before.text, x.text, x.to) : null;
      pending.value = next;
      if (commitTimer) clearTimeout(commitTimer);
      commitTimer = null;
      if (!next) return writeTyped(p);
      typed = placeIn(x);
      commitTimer = setTimeout(commitSoon, PENDING_COMMIT_MS);
    },
  );

  /** The pending format after `was` became `now` with the caret at `caret`: its text grew, shrank or
   * changed (Backspace, an accent put on a letter) between the same neighbours; null for another edit. */
  function edited(p: PendingFormat<SlideFormatChange>, was: string, now: string, caret: number) {
    const part = (t: string, a: number, b?: number) => Array.from(t).slice(a, b).join("");
    if (caret < p.at || part(was, 0, p.at) !== part(now, 0, p.at) || part(was, p.at + p.len) !== part(now, caret)) return null;
    return { ...p, len: caret - p.at };
  }

  /** The keys paused; a composition is not cut short. */
  function commitSoon() {
    commitTimer = null;
    if (o.typing.composing.value) commitTimer = setTimeout(commitSoon, PENDING_COMMIT_MS);
    else writeTyped();
  }

  /**
   * Writes the text typed under the pending format, and right behind it the format (one undo step): what
   * is typed or asked for later comes after both, so the format meets the text it is meant for.
   */
  function writeTyped(p = pending.value) {
    const t = typed;
    if (!p?.len || !t) return;
    if (commitTimer) clearTimeout(commitTimer);
    commitTimer = null;
    typed = null;
    if (pending.value?.len) pending.value = null;
    o.typing.flushUpTo(t.x, t.para, t.text);
    committed = track(commit(p, t));
  }

  /** The view goes away: what is not written yet is; null when nothing is. */
  function flush(): Promise<unknown> | null {
    writeTyped();
    pending.value = null;
    return running.size ? Promise.all(running) : null;
  }

  /** The shape whose paragraph on `slide` (from 0) has the text of `t` up to `end`; null when none has. */
  function shapeWith(t: Typed, slide: number, end: number): number | null {
    const shape = t.x.shape || o.typing.createdShape();
    const p = o.paragraphs().find((q) => q.slide === slide && sameBody(q, shape, t.cell) && q.shapePara === t.para);
    const start = (cps: string[]) => cps.slice(0, end).join("");
    return p && start(p.chars) === start(Array.from(t.text)) ? shape : null;
  }

  async function commit(p: PendingFormat<SlideFormatChange>, t: Typed) {
    const end = p.at + p.len;
    let version = "";
    const ok = await o.edits.runObject(
      async (host, base, slide) => {
        const shape = shapeWith(t, slide - 1, end);
        // The text was refused, and is kept with its own notice: there is nothing to format.
        if (shape === null) throw { kind: "refused", reason: "noChange", message: "no-such-text" };
        const res = await host.formatText(slide, shape, t.para, p.at, end, p.change, base, t.cell);
        version = res.fileVersion;
        return res;
      },
      [t.x.slide],
      undefined,
      undefined,
      { between: true },
    );
    if (ok && version) o.typing.setVersion(version);
    readSoon();
  }

  /** A control used right behind text typed under a pending format: that text keeps its format, the next
   * one gets the new one. It is known what is on there, so the keys that follow wait for no answer. */
  function goOn(id: string, value?: string): boolean {
    const [x, p] = [o.typing.session.value, pending.value];
    if (!x || x.held || !p?.len || !readout.value || !RUN_IDS.has(id) || x.from !== x.to || x.to !== p.at + p.len || caretWord(x.text, x.to)) return false;
    const now = patched(readout.value, p.change);
    const change = slideAction(id, value, now);
    writeTyped();
    if (change) pending.value = pendingWith<SlideFormatChange>(null, paraKey(x), x.to, change);
    seen = { key: paraKey(x), text: x.text };
    readout.value = change ? patched(now, change) : now;
    o.typing.refocus();
    return true;
  }

  /** Runs the control `id` (with the picked `value`); the keyboard goes back to the text. */
  const run = (id: string, value?: string) => (goOn(id, value) ? Promise.resolve() : track(change(id, value)));
  async function change(id: string, value?: string) {
    const begun = o.typing.session.value;
    writeTyped();
    await committed;
    // A toggle or a step decides from the paragraph's real format: the readout may be unread (key
    // pressed right after the caret moved) or stale. A guessed "not bold" bolds an already bold
    // word (no change), a guessed level 0 turns Shift+Tab into a no-op and Tab on a deeper
    // paragraph into a rewrite of the same level.
    if (!VALUE_IDS.has(id)) {
      await o.typing.flush();
      if (timer) clearTimeout(timer);
      timer = null;
      await read(o.typing.session.value ?? begun);
    }
    if (o.typing.session.value?.held) return;
    const change = slideAction(id, value, readout.value);
    if (!change) return o.typing.refocus();
    await o.typing.flush();
    // The view went away meanwhile: the text is where it was typed, if the file took it.
    const x = o.typing.session.value ?? begun;
    let r = x ? rangeOf(x) : null;
    if (x && !o.typing.session.value && shapeWith(placeIn(x), x.slide, cpLen(x.text)) === null) return;
    // A shape the first text has not created yet has nothing to format.
    if (x?.held) return;
    if (!x || !r || !x.shape) return o.typing.refocus();
    if (RUN_IDS.has(id) && r[0] === r[1] && x.text) {
      // A caret: the word it is inside, or a format kept for the next typed text.
      const w = caretWord(x.text, r[0]);
      if (!w) {
        pending.value = pendingWith(pending.value, paraKey(x), r[0], change);
        seen = { key: paraKey(x), text: x.text };
        readout.value = patched(readout.value, change);
        return o.typing.refocus();
      }
      r = w;
    }
    readout.value = patched(readout.value, change);
    let version = "";
    const ok = await o.edits.runObject(async (host, base, slide) => {
      const res = await host.formatText(slide, x.shape, x.para, r[0], r[1], change, base, x.cell);
      version = res.fileVersion;
      return res;
    }, [x.slide]);
    if (ok && version) o.typing.setVersion(version);
    o.typing.refocus();
    readSoon();
  }

  /** ⌘B ⌘I ⌘U ⌘] ⌘[ in the textarea. */
  function formatKey(e: KeyboardEvent): boolean {
    const id = slideKey(e);
    if (!id || !o.typing.session.value) return false;
    void run(id);
    return true;
  }

  /** Tab / Shift+Tab: the paragraph one level deeper or shallower. */
  function levelKey(dir: 1 | -1) {
    void run(dir > 0 ? "indentMore" : "indentLess");
  }

  /** The size of the bar on screen, 0 before it is drawn. */
  const drawn = ref({ w: 0, h: 0 });
  const measure = () => (drawn.value = { w: barEl.value?.offsetWidth ?? 0, h: barEl.value?.offsetHeight ?? 0 });
  watch(barEl, measure, { flush: "post" });
  const bump = () => {
    measure();
    tick.value++;
  };
  window.addEventListener("resize", bump);
  window.addEventListener("scroll", bump, true);
  onBeforeUnmount(() => {
    if (timer) clearTimeout(timer);
    void flush();
    window.removeEventListener("resize", bump);
    window.removeEventListener("scroll", bump, true);
  });

  /** Where the bar floats (viewport px): above the shape, below it when there is no room. */
  const style = computed(() => {
    void tick.value;
    const x = o.typing.session.value;
    const el = o.slideEl();
    if (!x || !el) return { display: "none" };
    const s = o.scale() || 1;
    const shape = o.layout()?.slides[o.current()]?.shapes.find((sh) => sh.id === String(x.shape));
    const f = shape?.frame ?? shape?.rect ?? x.box;
    const r = el.getBoundingClientRect();
    const [w, h] = [drawn.value.w || BAR_W, drawn.value.h || BAR_H];
    const above = r.top + f.y * s - h - GAP;
    const top = above >= 4 ? above : r.top + (f.y + f.h) * s + GAP;
    const left = Math.max(4, Math.min(r.left + f.x * s, window.innerWidth - w - 4));
    return { position: "fixed" as const, left: `${left}px`, top: `${Math.max(4, top)}px` };
  });

  return { readout, pending, barEl, visible, controls, style, run, formatKey, levelKey, read, writeTyped: () => writeTyped(), flush };
}
