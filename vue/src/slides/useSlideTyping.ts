/**
 * The user types on a slide: double-click (or Enter / F2 on the selected text)
 * puts one paragraph in edit mode, as the Word page view does in place but one paragraph at a
 * time. A hidden `<textarea>` at the caret holds the paragraph's text and takes the keys and
 * the IME (Telex, VNI, kana: nothing is saved between `compositionstart` and `compositionend`);
 * the caret and the selection are drawn over the canvas from the laid-out lines' carets, and
 * the typed text shows in an overlay at the paragraph while the file has not caught up.
 *
 * Saves: 400 ms after the last key, on blur, on Esc (which also leaves edit mode) and at Enter.
 * Enter splits the paragraph (the engine makes the new `a:p`; the session moves on to it at
 * once, the writes are queued in order), Shift+Enter is a line break (U+000B). Backspace at a
 * paragraph's start and Delete at its end join it with the paragraph before or after (one
 * write, `join`); at the shape's first or last paragraph they do nothing. A table
 * cell's paragraph and a group child's are typed in the same way (`cell`, `editShape`). ↑/↓ on the
 * first or last line and ←/→ at a paragraph's edge move the caret into the neighbouring paragraph
 * of the same text body; Shift+arrow selects within one paragraph only (the session holds
 * one paragraph), so there it stops at the paragraph's start or end. In a table cell Tab, the
 * arrows at the cell's edge, Ctrl+Tab and Alt+Shift+←/→ work as in PowerPoint
 * (`useSlideCellKeys`, P-GAPS). One write is one
 * step of the slide view's undo (`useSlideEdits.runText`, `pptx_revert_owner_edit`); ⌘Z while
 * the text is unsaved goes back to the saved text first, then through the saved steps.
 *
 * Text that could not be saved (the file changed, was being written, or cannot take the text)
 * is held (`TypingSession.held`, `slideHeld.ts`): the box stays open with it while the deck behind
 * it is read again, and nothing is written until the user says so (`saveHeld`, `discardHeld`).
 */
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import type { NewTextSpec, PptxSlideLayout, SlidePtRect } from "./types";
import type { SlidePort } from "./port";
import { reasonOf, type HeldReason, type HeldText, type TypingJob } from "./slideHeld";
import { emptiedPlace, REFUSED, type OwedChange } from "./useSlideChanges";
import { watchDeck } from "./slideDeckWatch";
import type { SlideParagraph } from "./slideText";
import { around, paragraphOf, splitText, tabAction, caretRect, cpIndex, editableParagraphAt, firstParagraphIn, isEditable, enterLine, moveVertical, onParagraph, paragraphBox, sameBody, setCaret, u16Index, wordRange, type CaretAt, type Taken } from "./slideTyping";
import { useSlideCellKeys } from "./useSlideCellKeys";
import { useSlideTypingDrawing } from "./useSlideTypingDrawing";
import { placed, useSlideHeld } from "./useSlideHeld";
import { writableAt, writableText } from "../text/writable";
import { useSlideTypingPointer } from "./useSlideTypingPointer";
import type { useSlideEdits } from "./useSlideEdits";
import type { useSlideSelection } from "./useSlideSelection";

/** Idle time after the last key before the text is saved. */
export const SAVE_IDLE_MS = 400;
const LINE_BREAK = "\u000b";

export interface TypingSession {
  /** 0-based slide, the id of the shape holding the text (a group's child, a table's frame),
   * the table cell and the paragraph's index in the text body. */
  slide: number;
  shape: number;
  cell: [number, number] | null;
  para: number;
  /** What the file has (written, or being written) and the typed text. */
  saved: string;
  text: string;
  /** The selection in the text, code points (`from === to`: a caret). */
  from: number;
  to: number;
  /** Which end of a wrap the caret is at (`CaretAt`): the start of the lower line when not given. */
  side?: CaretAt["side"];
  /** The x the caret keeps over several ↑ and ↓. */
  column?: number;
  /** The paragraph's box and first line height when editing began, slide points. */
  box: SlidePtRect;
  lineH: number;
  /** The file version this session expects the deck to show (its own writes move it). */
  version: string;
  /** The shape does not exist yet (an empty placeholder the slide has no shape for, a new text
   * box): the first text creates it, then `shape` is its id. */
  pending?: NewTextSpec;
  /** The text was not saved: it waits for the user. */
  held?: { reason: HeldReason; base: string | null; gone?: boolean };
}

export interface SlideTypingOptions {
  edits: ReturnType<typeof useSlideEdits>;
  /** Its file is the one typed in, the same until its last writes are done (`finish`). */
  port: Pick<SlidePort, "file" | "closing">;
  layout: () => PptxSlideLayout | null;
  paragraphs: () => SlideParagraph[];
  current: () => number;
  /** CSS px per point of the main slide. */
  scale: () => number;
  /** The main slide's element (its top-left is the slide's origin). */
  slideEl: () => HTMLElement | null;
  selection: ReturnType<typeof useSlideSelection>;
  /** Edit mode begins: the view drops its own selection. */
  onBegin: () => void;
  /** Gives the keyboard focus back to the view (after Esc). */
  focusRoot: () => void;
  /** A key with ⌘/Ctrl in edit mode (the format bar's ⌘B, ⌘I, ⌘U, ⌘], ⌘[); true when handled. */
  formatKey?: (e: KeyboardEvent) => boolean;
  /** Tab (+1) or Shift+Tab (-1) at the start of the paragraph: the bullet level (the format bar's). */
  levelKey?: (dir: 1 | -1) => void;
  /** The toolbar's element: focus moving into it does not end editing. */
  barEl?: () => HTMLElement | null;
  /** Shows a slide (0-based): the one of the next text that was not saved. */
  go?: (slide: number) => void;
  /** Adds a row below 0-based `row` of table `shape` (Tab in the last cell); true when written. */
  addTableRow?: (shape: number, row: number) => Promise<boolean>;
}

export function useSlideTyping(o: SlideTypingOptions) {
  const session = ref<TypingSession | null>(null);
  const input = ref<HTMLTextAreaElement | null>(null);
  const composing = ref(false);
  /** Writes are queued or running. */
  const writing = ref(false);
  const queue: TypingJob[] = [];
  /** How many writes were asked for and have not ended. */
  let asked = 0;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let waiters: (() => void)[] = [];
  /** Id of the shape the last creating write made: the session's later writes name it. */
  let created = 0;
  /** A join waits for the earlier writes: keys are held meanwhile. */
  let joining = false;
  /** Set while the view goes away: its last writes run (`finish`). */
  let leaving: Promise<void> | null = null;
  /** The write on its way, and the writes refused or given up while the view goes away. */
  let running: TypingJob | null = null;
  let lost: TypingJob[] = [];
  /** How often someone else's version of the deck was shown. A text typed before never goes over it unasked. */
  let changes = 0;

  const active = computed(() => session.value !== null);

  function setInput(el: unknown) {
    input.value = el instanceof HTMLTextAreaElement ? el : null;
  }

  // ─── The paragraph in the shown layout ───
  function locate(x: TypingSession | null = session.value, para = x?.para): SlideParagraph | null {
    if (!x) return null;
    return o.paragraphs().find((p) => p.slide === x.slide && sameBody(p, x.shape, x.cell) && p.shapePara === para) ?? null;
  }
  const cpLen = (s: string) => Array.from(s).length;

  /** The file does not show what was typed yet: the overlay draws the text meanwhile. */
  const stale = computed(() => {
    const x = session.value;
    return !!x && (!!x.held || x.text !== x.saved || writing.value || composing.value || o.layout()?.fileVersion !== x.version || !locate(x));
  });

  const { marks, overlay, inputPos } = useSlideTypingDrawing({ session, stale, locate, current: o.current });

  // ─── Text and selection in the textarea ───
  function pushToInput() {
    const el = input.value;
    const x = session.value;
    if (!el || !x) return;
    el.value = x.text;
    el.setSelectionRange(u16Index(x.text, x.from), u16Index(x.text, x.to));
    el.focus({ preventScroll: true });
  }

  function syncSelection() {
    const el = input.value;
    const x = session.value;
    if (!el || !x) return;
    const [from, to] = [cpIndex(el.value, el.selectionStart ?? 0), cpIndex(el.value, el.selectionEnd ?? 0)];
    if (from !== x.from || to !== x.to) Object.assign(x, { from, to, side: undefined, column: undefined });
  }

  function select(a: number, b: number, side?: CaretAt["side"], column?: number) {
    const x = session.value;
    if (!x) return;
    const n = cpLen(x.text);
    x.from = Math.max(0, Math.min(a, b, n));
    x.to = Math.max(0, Math.min(Math.max(a, b), n));
    Object.assign(x, { side, column });
    input.value?.setSelectionRange(u16Index(x.text, x.from), u16Index(x.text, x.to), a > b ? "backward" : "forward");
  }

  // ─── Writes ───
  function settle(): Promise<void> {
    if (!asked) return Promise.resolve();
    return new Promise((r) => waiters.push(r));
  }

  function stopTimer() {
    if (timer) clearTimeout(timer);
    timer = null;
  }

  /** Asks for a write behind every edit asked for before it. */
  function enqueue(j: Omit<TypingJob, "seen">) {
    const job: TypingJob = { ...j, seen: changes };
    const last = queue[queue.length - 1];
    const same = last && !last.join && !job.join && last.slide === job.slide && last.shape === job.shape && String(last.cell) === String(job.cell) && last.para === job.para;
    // Another edit asked for since comes between the two.
    if (same && last.turn === o.edits.asked()) return void (last.text = job.text);
    queue.push(job);
    asked++;
    writing.value = true;
    const done = o.edits.typed(() => write(job));
    job.turn = o.edits.asked();
    void done.finally(ended);
  }

  function ended() {
    if (--asked) return;
    writing.value = false;
    const w = waiters;
    waiters = [];
    w.forEach((r) => r());
    if (!session.value && !leaving) held.openNext();
  }

  async function write(job: TypingJob) {
    // Given up with one before it.
    if (!queue.includes(job)) return;
    queue.splice(queue.indexOf(job), 1);
    running = job;
    try {
      if (job.shape === 0 && !job.create) job.shape = created;
      // Someone else's version is shown since the text was typed, or its slide is gone: it is not written.
      const late = job.seen !== changes || !!job.gone;
      const step = { slide: job.slide, shape: job.shape, para: job.para, text: job.text, cell: job.cell, join: job.join };
      const { res, error } = late ? { res: null, error: null } : job.create ? await o.edits.writeCreate(job.slide, job.create, job.text, [job.slide - 1]) : await o.edits.writeText(step, [job.slide - 1]);
      if (res) {
        if (session.value) session.value.version = res.fileVersion;
        if ("shapeId" in res) {
          created = res.shapeId;
          if (job.owner && session.value === job.owner) session.value.shape = res.shapeId;
        }
      } else if (error?.kind === "refused" && error.reason === "noChange") {
        // The file has this text already.
      } else {
        // Nothing was written: the later jobs address paragraphs that may not be there.
        const unsaved = [job, ...queue.splice(0)];
        if (error?.kind === "refused" && error.reason === "notFound") job.gone = true;
        job.reason = reasonOf(error, late);
        if (leaving) {
          lost.push(...unsaved);
          session.value = null;
        } else hold(error?.kind === "refused" && !job.gone ? "failed" : job.reason, unsaved);
      }
    } finally {
      running = null;
    }
  }

  // ─── Text that was not saved ───
  const held = useSlideHeld({
    edits: o.edits,
    layout: o.layout,
    paragraphs: o.paragraphs,
    current: o.current,
    onBegin: o.onBegin,
    focusRoot: o.focusRoot,
    go: o.go,
    session,
    input,
    composing,
    writing,
    stopTimer,
    pushToInput,
    enqueue,
  });
  const { waiting, hold, blocked } = held;

  /** The creating part of the session's first write; it is made once. */
  function takeCreate(x: TypingSession): Pick<TypingJob, "create" | "owner"> {
    const create = x.pending;
    x.pending = undefined;
    return create ? { create, owner: x } : {};
  }

  /** Queues the unsaved text of the session as one write. */
  function flushText() {
    stopTimer();
    const x = session.value;
    if (!x || x.held || x.text === x.saved || composing.value) return;
    ask(x, x.text);
  }

  /** Asks for the write of the session's text as it was at `text`. */
  function ask(x: TypingSession, text: string) {
    const job = { ...placed(x), slide: x.slide + 1, text, ...takeCreate(x) };
    x.saved = text;
    enqueue(job);
  }

  /** The text typed in paragraph `para` of the session `x`, as it was at `text`, is written ahead of what
   * was typed since. */
  function flushUpTo(x: TypingSession, para: number, text: string) {
    if (session.value === x && x.para === para && !x.held && x.saved !== text && x.saved !== x.text) ask(x, text);
  }

  function scheduleSave() {
    stopTimer();
    if (composing.value || !session.value) return;
    timer = setTimeout(flushText, SAVE_IDLE_MS);
  }

  /** The text has "\n" (Enter, a pasted paragraph break): the whole text is one write, the
   * session moves on to the paragraph the caret is in. */
  function splitAtBreaks() {
    const x = session.value;
    if (!x) return;
    stopTimer();
    const { full, k, part, at } = splitText(x.text, x.to);
    const job = { ...placed(x), slide: x.slide + 1, text: full, ...takeCreate(x) };
    x.para += k;
    x.text = x.saved = part;
    setCaret(x, at);
    enqueue(job);
    pushToInput();
  }

  // ─── Begin and end ───
  /** Starts editing paragraph `p` with the caret at `caret` (or `range` selected). */
  function begin(p: SlideParagraph, caret: number, range?: Taken): boolean {
    const l = o.layout();
    if (!l || !isEditable(p) || !p.lines.length || !o.edits.editable.value) return false;
    if (o.edits.readOnly.value) {
      o.edits.notify("canvas_edit_busy_notice", true);
      return false;
    }
    if (blocked()) return false;
    flushText();
    const text = p.chars.join("");
    const n = cpLen(text);
    const [from, to, side, column] = range ?? [caret, caret];
    session.value = {
      slide: p.slide,
      shape: Number(p.editShape),
      cell: p.cell,
      para: p.shapePara as number,
      saved: text,
      text,
      from: Math.max(0, Math.min(from, n)),
      to: Math.max(0, Math.min(to, n)),
      side,
      column,
      box: paragraphBox(p),
      lineH: p.lines[0].rect.h,
      version: l.fileVersion,
    };
    o.onBegin();
    if (input.value) pushToInput();
    void nextTick().then(pushToInput);
    return true;
  }

  /** Starts typing into an empty paragraph of a shape the file may not have yet: `shape` is
   * its id, or 0 with `spec` for the shape the first text creates. */
  function beginNew(n: { shape: number; spec?: NewTextSpec; box: SlidePtRect; lineH: number }): boolean {
    const l = o.layout();
    if (!l || !o.edits.editable.value) return false;
    if (o.edits.readOnly.value) {
      o.edits.notify("canvas_edit_busy_notice", true);
      return false;
    }
    if (blocked()) return false;
    flushText();
    session.value = { slide: o.current(), shape: n.shape, cell: null, para: 0, saved: "", text: "", from: 0, to: 0, box: n.box, lineH: n.lineH, version: l.fileVersion, pending: n.spec };
    o.onBegin();
    void nextTick().then(pushToInput);
    return true;
  }

  /** Leaves edit mode: the unsaved text is written; resolves when every write is done. The box of
   * a held text stays open. */
  async function end(refocus = false): Promise<void> {
    if (!session.value?.held) {
      // A composition ends as it stands.
      composing.value = false;
      flushText();
      session.value = null;
    }
    if (refocus) o.focusRoot();
    await settle();
  }

  // ─── The mouse on the slide ───
  const pointer = useSlideTypingPointer({
    session,
    shown: () => (stale.value ? null : locate()),
    locate: () => locate(),
    scale: o.scale,
    slideEl: o.slideEl,
    current: o.current,
    select,
    focus: (refill) => (refill ? pushToInput() : input.value?.focus({ preventScroll: true })),
    end: () => end(),
  });
  const { pointOf } = pointer;

  /** A double-click: puts the paragraph under it in edit mode with the word selected (or, in
   * edit mode, selects the word). Returns true when it began or changed editing. */
  function onDblClick(e: MouseEvent): boolean {
    const l = o.layout();
    const pt = pointOf(e);
    if (!l || !pt) return false;
    if (pointer.onHeld(e)) return true;
    const x = session.value;
    const here = x && x.slide === o.current() && !stale.value ? locate(x) : null;
    if (x && here && onParagraph(here, pt.x, pt.y)) {
      select(...wordRange(here, pt.x, pt.y));
      return true;
    }
    const p = editableParagraphAt(l, o.paragraphs(), o.current(), pt.x, pt.y);
    if (!p) return false;
    return begin(p, 0, wordRange(p, pt.x, pt.y));
  }

  /** Enter or F2 on the view: edits the paragraph the text selection (or the marked shape) is
   * in; true when edit mode began. */
  function beginFromSelection(shape: SlidePtRect | null): boolean {
    const l = o.layout();
    if (!l || session.value) return false;
    const { sel, reading } = o.selection;
    const picked = paragraphOf(o.paragraphs(), o.current(), sel.value, reading());
    if (picked) return begin(picked.p, picked.caret, picked.range);
    const p = shape ? firstParagraphIn(o.paragraphs(), o.current(), shape) : null;
    return p ? begin(p, Array.from(p.chars).length) : false;
  }

  // ─── Joining paragraphs (Backspace at the start, Delete at the end) ───
  /** Joins paragraph `x.para + dir` (-1: the one before, 1: the one after) with the session's
   * one in one write; the session goes on in the joined paragraph with the caret at the seam.
   * Nothing happens at the first or last paragraph, or before the shape exists. */
  async function join(dir: -1 | 1) {
    const x = session.value;
    if (!x || x.pending || (dir < 0 && x.para === 0)) return;
    joining = true;
    try {
      flushText();
      await settle();
      if (session.value !== x || x.held) return;
      const other = locate(x, x.para + dir);
      if (!other) return;
      const otherText = other.chars.join("");
      const first = dir < 0 ? x.para - 1 : x.para;
      enqueue({ ...placed(x), slide: x.slide + 1, para: first, text: "", join: true });
      const seam = dir < 0 ? cpLen(otherText) : cpLen(x.text);
      x.para = first;
      x.text = dir < 0 ? otherText + x.text : x.text + otherText;
      x.saved = x.text;
      setCaret(x, seam);
      x.box = around(paragraphBox(other), x.box);
      if (dir < 0) x.lineH = other.lines[0]?.rect.h ?? x.lineH;
      pushToInput();
    } finally {
      joining = false;
    }
  }

  // ─── Crossing into the neighbouring paragraph or cell (P-GAPS) ───
  /** Moves the session to the paragraph `find` gives, with `range(p)` selected; the unsaved
   * text is written first (keys are held meanwhile). False when there is no such paragraph. */
  function goTo(find: () => SlideParagraph | null, range: (p: SlideParagraph) => Taken): boolean {
    const x = session.value;
    if (!x || x.pending || !find()) return false;
    const go = () => {
      const p = session.value === x && !x.held ? find() : null;
      if (p) begin(p, 0, range(p));
    };
    if (x.text === x.saved && !writing.value) {
      go();
      return true;
    }
    joining = true;
    flushText();
    void settle()
      .then(go)
      .finally(() => (joining = false));
    return true;
  }

  /** Paragraph `x.para + dir` of the same text body, the caret at `caret(p)`. */
  function cross(dir: -1 | 1, caret: (p: SlideParagraph) => Taken): boolean {
    const x = session.value;
    if (!x || x.para + dir < 0) return false;
    const para = x.para + dir;
    return goTo(
      () => locate(x, para),
      caret,
    );
  }

  /** ↑/↓ at the first or last line: the neighbouring paragraph's last or first line. */
  const crossVertical = (column: number, dir: -1 | 1) => cross(dir, (q) => enterLine(q, dir, column));

  const cells = useSlideCellKeys({
    paragraphs: o.paragraphs,
    session: () => session.value,
    goTo,
    begin: (p, caret) => begin(p, caret),
    end: () => end(),
    focusRoot: o.focusRoot,
    insert: (t) => insert(t),
    levelKey: o.levelKey,
    addTableRow: o.addTableRow,
  });

  // ─── Keys, input and composition (the textarea's events) ───
  function insert(text: string) {
    const el = input.value;
    if (!el) return;
    el.setRangeText(text, el.selectionStart ?? 0, el.selectionEnd ?? 0, "end");
    onInput();
  }

  function onInput() {
    const el = input.value;
    const x = session.value;
    if (!el || !x) return;
    // Typed at a wrap, the text goes on where the caret was seen.
    const side = x.side;
    // What no file can hold goes before it is sent. The textarea keeps it while text is composed:
    // a new value would end the composition.
    x.text = writableText(el.value, LINE_BREAK);
    if (!composing.value && x.text !== el.value) {
      const [a, b] = [el.selectionStart ?? 0, el.selectionEnd ?? 0].map((at) => writableAt(el.value, at));
      const direction = el.selectionDirection;
      el.value = x.text;
      el.setSelectionRange(a, b, direction);
    }
    syncSelection();
    x.side = side;
    // A held text may have several paragraphs; it is written when the user saves it.
    if (composing.value || x.held) return;
    if (/[\r\n]/.test(x.text)) splitAtBreaks();
    else scheduleSave();
  }

  function onCompositionStart() {
    composing.value = true;
    stopTimer();
  }
  function onCompositionEnd() {
    composing.value = false;
    onInput();
  }

  /** ⌘Z / ⌘⇧Z: unsaved typing goes back to the saved text first, then the saved steps. */
  async function undoRedo(redo: boolean) {
    const x = session.value;
    if (x?.held) return;
    if (x && !redo && x.text !== x.saved) {
      stopTimer();
      x.text = x.saved;
      setCaret(x, cpLen(x.text));
      pushToInput();
      return;
    }
    await end();
    o.focusRoot();
    await (redo ? o.edits.redo() : o.edits.undo());
  }

  /** Keys in a held text: the textarea's own, with a line break, a tab and Esc as elsewhere here. */
  function onHeldKeydown(e: KeyboardEvent) {
    const own = e.key === "Escape" || (e.key === "Enter" && e.shiftKey) || (e.key === "Tab" && !e.shiftKey);
    e.stopPropagation();
    if (own || e.key === "Tab") e.preventDefault();
    if (e.key === "Escape") o.focusRoot();
    else if (own) insert(e.key === "Tab" ? "\t" : LINE_BREAK);
    else requestAnimationFrame(syncSelection);
  }

  function onKeydown(e: KeyboardEvent) {
    const x = session.value;
    if (!x) return;
    if (e.isComposing || e.keyCode === 229 || composing.value) return;
    if (x.held) return onHeldKeydown(e);
    const mod = e.metaKey || e.ctrlKey;
    const k = e.key.toLowerCase();
    if (joining) {
      e.preventDefault();
      e.stopPropagation();
      return;
    }
    const caret = x.from === x.to && !mod && !e.altKey && !e.shiftKey;
    if (caret && ((e.key === "Backspace" && x.from === 0) || (e.key === "Delete" && x.to === cpLen(x.text)))) {
      // The textarea has nothing to delete here: the paragraphs join (or, at the shape's
      // first or last paragraph, nothing happens).
      e.preventDefault();
      e.stopPropagation();
      void join(e.key === "Backspace" ? -1 : 1);
      return;
    }
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      void end(true);
    } else if (e.key === "Enter") {
      e.preventDefault();
      e.stopPropagation();
      insert(e.shiftKey ? LINE_BREAK : "\n");
    } else if (mod && o.formatKey?.(e)) {
      e.preventDefault();
      e.stopPropagation();
    } else if (mod && !e.altKey && (k === "z" || k === "y")) {
      e.preventDefault();
      e.stopPropagation();
      void undoRedo(k === "y" || e.shiftKey);
    } else if ((e.key === "ArrowUp" || e.key === "ArrowDown") && !mod && !e.altKey) {
      e.preventDefault();
      e.stopPropagation();
      const p = stale.value ? null : locate(x);
      const dir = e.key === "ArrowUp" ? -1 : 1;
      const backward = input.value?.selectionDirection === "backward";
      const focus = backward ? x.from : x.to;
      const fixed = backward ? x.to : x.from;
      const at: CaretAt = { offset: focus, side: x.side ?? "after" };
      // Unsaved typing: the lines the file last showed tell whether the caret is on the edge line.
      const known = p ?? locate(x);
      const column = x.column ?? (known ? caretRect(known, focus, at.side).x : 0);
      const next = known && moveVertical(known, at, dir, column);
      const moved = p && next;
      if (!e.shiftKey && known && !next && (crossVertical(column, dir) || cells.vertical(x, column, dir))) return;
      const target = moved?.offset ?? (dir < 0 ? 0 : cpLen(x.text));
      select(e.shiftKey ? fixed : target, target, moved?.side, moved ? column : undefined);
    } else if (caret && ((e.key === "ArrowLeft" && x.from === 0) || (e.key === "ArrowRight" && x.to === cpLen(x.text)))) {
      // At the paragraph's edge the caret goes on into the neighbouring paragraph.
      const left = e.key === "ArrowLeft";
      if (cross(left ? -1 : 1, (q) => (left ? [q.chars.length, q.chars.length] : [0, 0])) || cells.horizontal(x, left)) {
        e.preventDefault();
        e.stopPropagation();
      }
    } else if (x.cell && cells.onKey(e)) {
      e.preventDefault();
      e.stopPropagation();
    } else if (e.key === "Tab" && !mod && !e.altKey) {
      e.preventDefault();
      e.stopPropagation();
      const a = tabAction(e.shiftKey, x.from, x.to);
      if (a === "tab") insert("\t");
      else o.levelKey?.(a === "deeper" ? 1 : -1);
    } else if (e.key === "Tab") {
      e.preventDefault();
    } else {
      requestAnimationFrame(syncSelection);
    }
  }

  function onBlur(e?: FocusEvent) {
    // Focus going to the format bar's size or font box keeps the session.
    const to = e?.relatedTarget;
    if (to instanceof Node && o.barEl?.()?.contains(to)) return;
    void end();
  }

  /** Writes the unsaved text and waits for every write (before a format change reads the file). */
  async function flush(): Promise<void> {
    flushText();
    await settle();
  }

  /** The text the file does not have, a line per paragraph; `changed`: slides with one that was to be emptied. */
  function owed(): OwedChange | null {
    const jobs = [...lost, ...(running ? [running] : []), ...queue].filter((j) => !j.join);
    const x = session.value;
    const typed = [...(x && (x.held || x.text !== x.saved) ? [x] : []), ...waiting.value];
    const base = (x: TypingSession | HeldText) => (x === session.value ? (x.held ? x.held.base : x.saved) : (x as HeldText).base);
    const list = [...jobs.map((j) => ({ ...j, slide: j.slide - 1 })), ...typed.map((x) => ({ slide: x.slide, shape: x.shape, cell: x.cell, para: x.para, text: x.text, base: base(x) }))];
    const texts = list.filter((j) => j.text);
    // Emptied: a paragraph that had a text, or may have had one.
    const emptied = list.filter((j) => !j.text && j.base !== "");
    if (!texts.length && !emptied.length) return null;
    const text = texts.map((j) => j.text).join("\n").replace(/\u000b/g, "\n");
    const e = emptied[0];
    const place = texts.length ? `slide=${texts[0].slide + 1}` : emptied.length > 1 ? REFUSED : emptiedPlace(e.slide, e.shape, e.cell, e.para);
    return { place, text, ...(emptied.length ? { changed: [...new Set(emptied.map((j) => j.slide + 1))] } : {}) };
  }

  /** Runs the queued writes, and what follows from them, to their end. */
  async function drain() {
    do {
      await settle();
      // A join or a move to another paragraph goes on after the writes before it.
      await new Promise((r) => setTimeout(r, 10));
    } while (asked || joining || o.edits.saving.value);
  }

  /** The view goes away (closed, another file shown in it, or `window`: its window closes): what
   * was typed is written, a composition as it stands; a held text is not written but kept for
   * the user, as one whose last write failed. Null when nothing is owed. */
  function finish(window = false): Promise<void> | null {
    if (leaving) return leaving;
    composing.value = false;
    flushText();
    if (!asked && !joining && !o.edits.saving.value && !session.value?.held) return null;
    leaving = o.port.closing.lastWrites({ run: drain, owed }, window).then(() => {
      leaving = null;
      lost = [];
      // The notice has the text now; a window that stays after all keeps its box.
      if (!window) session.value = null;
      if (!window) waiting.value = [];
    });
    return leaving;
  }

  /** The file version after a write of the session's own that is not a text write. */
  function setVersion(v: string) {
    if (session.value) session.value.version = v;
  }

  /** Puts the keyboard back in the textarea (after the format bar was used). */
  function refocus() {
    if (session.value) pushToInput();
  }

  // ─── The deck changes under the session ───
  const deck = watchDeck(o, (to, foreign) => {
    const x = session.value;
    if (foreign) changes++;
    // Another writer changed the file: the paragraph may be gone.
    if (foreign && x && !x.held) {
      if (x.text !== x.saved || composing.value) x.held = { reason: "conflict", base: x.saved };
      else {
        stopTimer();
        session.value = null;
        o.edits.notify("canvas_edit_conflict", true);
      }
    }
    if (!foreign && x && !x.held) {
      const slide = to(x.slide);
      if (slide !== null) Object.assign(x, { slide, version: o.layout()!.fileVersion });
      else if (x.text !== x.saved || composing.value) x.held = { reason: "conflict", base: x.saved, gone: true };
      else {
        stopTimer();
        session.value = null;
      }
    }
    held.follow(to, [...(running ? [running] : []), ...queue]);
    if (session.value?.held) hold(session.value.held.reason, []);
  });
  watch(
    () => o.edits.readOnly.value,
    (ro) => {
      if (ro && session.value) void end();
    },
  );
  // Another file is shown: its paragraphs are not the ones typed in.
  watch(
    () => o.port.file.key(),
    () => {
      stopTimer();
      session.value = null;
      waiting.value = [];
      deck.forget();
    },
  );
  watch(o.current, () => {
    if (session.value && session.value.slide !== o.current()) void end();
  });

  // A closed window skips onBeforeUnmount: its close request flushes (project windows).
  o.port.closing.onWindowClose(() => finish(true));
  onBeforeUnmount(() => {
    pointer.dispose();
    finish();
  });

  return {
    session,
    active,
    composing,
    writing,
    stale,
    held: held.view,
    saveHeld: held.save,
    discardHeld: held.discard,
    marks,
    overlay,
    inputPos,
    setInput,
    begin,
    beginNew,
    end,
    settle,
    flush,
    flushText,
    flushUpTo,
    finish,
    leaving: () => leaving,
    /** Id of the shape the last text without one has made. */
    createdShape: () => created,
    setVersion,
    refocus,
    beginFromSelection,
    onDblClick,
    onMouseDown: pointer.onMouseDown,
    onPointerDown: pointer.onPointerDown,
    onKeydown,
    onInput,
    onCompositionStart,
    onCompositionEnd,
    onBlur,
    syncSelection,
    undoRedo,
  };
}
