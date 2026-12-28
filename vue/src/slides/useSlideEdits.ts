/**
 * The file side of the thumbnail strip's structure edits: add, duplicate, delete
 * and move slides through `pptx_edit_slides` (the host's edit flow: busy check, version
 * check, gate, one revision, atomic write). After each write the deck is read again and the
 * affected slides are selected.
 *
 * As the spreadsheet grid's structure edits, one action is one undo step: ⌘Z writes
 * the revision snapshot back (`pptx_revert_owner_edit`, refused unless the file is still what
 * that edit wrote), ⌘⇧Z runs the action again. A write from outside clears the
 * history; a conflict reloads and clears it; a busy file is read-only ("Read-only") for a while.
 */
import { computed, effectScope, onBeforeUnmount, onUnmounted, ref, shallowRef, watch } from "vue";
import type { SlideTextKey } from "./slideMessages";
import type { PptxSlideLayout, SlideEditOp, SlideTextAt, NewTextSpec, SlideNewTextResult, SlideTextError, SlideTextResult, SlideObjectResult } from "./types";
import { slideEditErrorOf, slideTextErrorOf } from "./errors";
import type { SlideHost, SlidePort } from "./port";
import { arranged, watchDeck, type SlideMap } from "./slideDeckWatch";
import { refusalKey } from "./slideTyping";

/** One paragraph's text written by the user typing on a slide. */
export interface SlideTextStep extends SlideTextAt {
  /** 1-based slide, shape id, 0-based paragraph in the shape and the whole text written (a
   * table cell's paragraph with `cell`; a join of the next paragraph with `join`). */
  slide: number;
  shape: number;
  para: number;
  text: string;
}

/** The optional `editText` argument of a step: only when it names a cell or a join. */
const atOf = (s: SlideTextStep): [SlideTextAt] | [] => (s.cell || s.join ? [{ cell: s.cell ?? null, join: !!s.join }] : []);

/** One per-slide write to the file shown, at the version the viewer shows; `slide` (from 1): where the
 * slide it was asked for is by then. */
export type ObjectCall = (host: SlideHost, baseVersion: string, slide: number) => Promise<SlideObjectResult>;

/** How an object edit waits for its turn. */
export interface ObjectTurn {
  /** It finds its own shape, also in a deck someone else changed, and says where the file has it (`changeAt`). */
  follows?: () => string;
  /** What was typed is not asked for ahead of it: it comes between two texts. */
  between?: true;
}

export interface SlideEditStep {
  /** Empty for a text step. */
  ops: SlideEditOp[];
  /** Set when the step is a typed paragraph (redo writes it again). */
  text?: SlideTextStep;
  /** Set when the step is a per-slide edit (notes, image, shape, layout); redo calls it again. */
  call?: (host: SlideHost, baseVersion: string) => Promise<SlideObjectResult>;
  revisionId: string;
  /** The selection (0-based) before the edit, restored by undo. */
  before: number[];
  /** Where the edit put the slides, when it is one of their order. */
  moved?: ReturnType<typeof arranged>;
}

export interface SlideEditsOptions {
  port: Pick<SlidePort, "file" | "host" | "useBusy" | "refusalText" | "closing">;
  /** The file is locked by policy (Sources, trash, .amba): no edit is offered or sent. */
  locked?: () => boolean;
  layout: () => PptxSlideLayout | null;
  /** Reads the deck again (resolves once the new layout is shown). */
  reload: () => Promise<void>;
  /** Selects these 0-based slides (the first becomes the current one). */
  select: (slides: number[]) => void;
  /** Counts the slides the person has gone to. */
  chosen: () => number;
}

const UNDO_LIMIT = 100;
const NOTICE_MS = 4000;
/** How long a refused (busy) write keeps the strip read-only. */
const BUSY_MS = 4000;
/** How long the "save a .pptx copy" offer stays after a refused `.ppt` edit. */
const PPT_REFUSED_MS = 10_000;

/** The host starts a refusal of an edit a `.ppt` cannot save with its code (`ppt_shape_unsupported: …`). */
export const isPptRefusal = (message: string) => /^\s*ppt_[a-z]+_unsupported\b/.test(message);

/** An object change (a move, a table, a picture …) on its way to the file; `slide` counts from 1. */
export interface SlideChange {
  slide: number;
  /** Says where the file has it (`changeAt`). */
  place?: () => string;
}

export function useSlideEdits(o: SlideEditsOptions) {
  const saving = ref(false);
  const undoStack = ref<SlideEditStep[]>([]);
  const redoStack = ref<SlideEditStep[]>([]);
  const notice = shallowRef<{ text: SlideTextKey; params?: Record<string, string>; warn: boolean } | null>(null);
  const busyUntil = ref(0);
  const now = ref(Date.now());
  /** Versions our own writes produced (the layout showing one is not an outside write): the one each was
   * made of, and where its slides went. */
  const own = new Map<string, { base: string; to: SlideMap }>();
  /** Where the slides of version `was` are in `now`; null when not only own edits are between them. */
  function moved(was: string, now: string): SlideMap | null {
    const steps: SlideMap[] = [];
    for (let v = now; v !== was; ) {
      const step = own.get(v);
      if (!step || steps.length > own.size) return null;
      steps.unshift(step.to);
      v = step.base;
    }
    return (i) => steps.reduce<number | null>((at, to) => (at === null ? null : to(at)), i);
  }
  /** Object changes that have not ended, and while the view goes away (`useSlideChanges`) those the file did not take. */
  const changes = { open: new Set<SlideChange>(), refused: null as SlideChange[] | null };
  let noticeTimer: ReturnType<typeof setTimeout> | null = null;
  let busyTimer: ReturnType<typeof setTimeout> | null = null;

  const { port } = o;
  const fileBusy = port.useBusy();
  const locked = computed(() => !!o.locked?.());
  const editable = computed(() => !locked.value && port.file.has() && /\.(pptx|pptm|ppt)$/i.test(port.file.name()));
  /** A PowerPoint 97–2003 file: edited and saved as `.ppt`, except what it cannot hold. */
  const isPpt = computed(() => /\.ppt$/i.test(port.file.name()));
  /** An edit the `.ppt` could not take was refused (`ppt_*_unsupported`): offers "Save a .pptx copy". */
  const pptRefused = ref(false);
  /** The refusal's own phrase (`ppt_shape_unsupported`), else null: the generic text shows. */
  const pptRefusedText = ref<string | null>(null);
  let pptTimer: ReturnType<typeof setTimeout> | null = null;
  // A deck shown by its first slides is edited once all are there.
  const readOnly = computed(() => !!o.layout()?.partial || fileBusy.busy.value || busyUntil.value > now.value);
  const canEdit = computed(() => editable.value && !readOnly.value && !saving.value && !!o.layout());

  function notify(text: SlideTextKey, warn = false, params?: Record<string, string>) {
    notice.value = { text, params, warn };
    if (noticeTimer) clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => (notice.value = null), NOTICE_MS);
  }

  function clearHistory() {
    undoStack.value = [];
    redoStack.value = [];
  }

  // A write from outside ends this session's undo history.
  watch(
    () => o.layout()?.fileVersion,
    (v, prev) => {
      if (v && prev && v !== prev && !own.has(v)) clearHistory();
    },
  );
  watch(port.file.key, () => {
    clearHistory();
    own.clear();
    pptRefused.value = false;
  });

  function refusePpt(message: string) {
    pptRefused.value = true;
    pptRefusedText.value = port.refusalText(message);
    if (pptTimer) clearTimeout(pptTimer);
    pptTimer = setTimeout(() => (pptRefused.value = false), PPT_REFUSED_MS);
  }

  function setBusy() {
    now.value = Date.now();
    busyUntil.value = now.value + BUSY_MS;
    if (busyTimer) clearTimeout(busyTimer);
    busyTimer = setTimeout(() => (now.value = Date.now()), BUSY_MS + 10);
  }

  function showError(e: unknown) {
    const err = slideEditErrorOf(e);
    const refusal = slideTextErrorOf(e);
    if (refusal.kind === "refused") {
      // A refused format or text write (nothing was written); "already so" shows nothing.
      if (refusal.reason !== "noChange") notify(refusalKey(refusal.reason), true);
    } else if (isPptRefusal(err.message)) {
      refusePpt(err.message);
    } else if (err.kind === "conflict") {
      clearHistory();
      notify("canvas_edit_conflict", true);
      void o.reload();
    } else if (err.kind === "busy") {
      setBusy();
      notify("canvas_edit_busy_notice", true);
    } else {
      notify("canvas_edit_failed", true, { error: err.message });
    }
  }

  // ─── The order of the edits ───
  /** The edit asked for last, until it has ended. */
  let last: Promise<unknown> | null = null;
  /** An edit of the slides' order is not done yet; how many undos and redos are not. */
  let arranging = false;
  const steps = shallowRef(0);
  /** How often someone else's version of the deck was shown. */
  let foreign = 0;
  /** What still has to be watched when the view is gone: edits that wait then have their slides, too. */
  const scope = effectScope(true);
  const lasting = (watching: () => unknown) => void scope.run(watching);
  onUnmounted(async () => {
    while (last || port.closing.leaving()) {
      await (last ?? port.closing.leaving());
      await new Promise((r) => setTimeout(r, 0));
    }
    scope.stop();
  });
  /** The slides of the object edits that wait or run. */
  const places = new Set<{ slide: number | null }>();
  const deck = watchDeck({ edits: { saving, isOwn: (v) => own.has(v), moved, lasting }, layout: o.layout }, (to, theirs) => {
    if (theirs) foreign++;
    for (const p of places) p.slide = p.slide === null ? null : to(p.slide);
  });
  watch(port.file.key, () => deck.forget());
  /** What waits for a moment before it asks (`before`) comes ahead of every other edit: moves, and what was typed. */
  let waits = { moves: () => {}, typed: () => {} };
  function first() {
    waits.moves();
    waits.typed();
  }
  /** How many edits were asked for. */
  let asked = 0;

  /**
   * Runs `edit` once every edit asked for earlier has ended, so the file gets them in the order the
   * user made them. An edit names slides and shapes of the deck it was asked on: `overtaken` runs
   * instead when someone else's version is shown by then.
   */
  function inTurn<T>(edit: () => Promise<T>, overtaken?: () => T): Promise<T> {
    asked++;
    const seen = foreign;
    const job = async () => (overtaken && seen !== foreign ? overtaken() : edit());
    const mine = last ? last.then(job) : job();
    const end: Promise<unknown> = mine.catch(() => {}).then(() => last === end && (last = null));
    last = end;
    return mine;
  }
  const conflict = { kind: "conflict", message: "deck-changed" } as const;

  /** An edit of the slides themselves, an undo or a redo is a change like those of the objects. */
  async function asChange(before: number[], edit: () => Promise<boolean>): Promise<boolean> {
    const change: SlideChange = { slide: (before[0] ?? 0) + 1 };
    changes.open.add(change);
    try {
      return await edit();
    } finally {
      changes.open.delete(change);
    }
  }
  const refuse = (before: number[]) => (changes.refused?.push({ slide: (before[0] ?? 0) + 1 }), false);

  /** One write at the shown version; the deck is read again before the next one. */
  async function write<T extends { fileVersion: string }>(
    call: (host: SlideHost, base: string) => Promise<T>,
    /** Handles an error itself (true) instead of the usual notice. */
    onError?: (e: unknown) => boolean,
    to: SlideMap = (i) => i,
  ): Promise<T | null> {
    const host = port.host();
    const base = o.layout()?.fileVersion;
    if (!host || !base) return null;
    saving.value = true;
    try {
      const res = await call(host, base);
      pptRefused.value = false;
      own.set(res.fileVersion, { base, to });
      await o.reload();
      return res;
    } catch (e) {
      if (!onError?.(e)) showError(e);
      return null;
    } finally {
      saving.value = false;
    }
  }

  /** Runs `turn` when the edits asked for before it have ended: it writes what was typed (`writeText`,
   * `writeCreate`), and sees to it itself that the text still has its place. */
  function typed(turn: () => Promise<void>): Promise<void> {
    waits.moves();
    return inTurn(turn);
  }

  /**
   * Writes one paragraph's text typed on a slide (`pptx_edit_text`) as one undo step; only in
   * its turn (`typed`). `error` is set when nothing was written (a refusal shows its own notice, a
   * conflict reloads the deck, `noChange` shows nothing).
   */
  async function writeText(step: SlideTextStep, before: number[]): Promise<{ res: SlideTextResult | null; error: SlideTextError | null }> {
    if (!editable.value) return { res: null, error: null };
    if (readOnly.value) {
      notify("canvas_edit_busy_notice", true);
      return { res: null, error: { kind: "busy", message: "busy" } };
    }
    let error: SlideTextError | null = null;
    const res = await write(
      (host, base) => host.editText(step.slide, step.shape, step.para, step.text, base, ...atOf(step)),
      (e) => {
        error = slideTextErrorOf(e);
        if (error.kind !== "refused") return false;
        if (error.reason !== "noChange") notify(refusalKey(error.reason), true);
        return true;
      },
    );
    if (res?.revisionId) {
      undoStack.value.push({ ops: [], text: step, revisionId: res.revisionId, before });
      if (undoStack.value.length > UNDO_LIMIT) undoStack.value.shift();
      redoStack.value = [];
    }
    return { res, error: res ? null : error };
  }

  /**
   * Creates a text shape with its first text (`pptx_create_text_shape`) as one
   * undo step: undo takes the shape and its text away together, redo creates it again. The
   * result and error are as `writeText`'s.
   */
  async function writeCreate(slide: number, spec: NewTextSpec, text: string, before: number[]): Promise<{ res: SlideNewTextResult | null; error: SlideTextError | null }> {
    if (!editable.value) return { res: null, error: null };
    if (readOnly.value) {
      notify("canvas_edit_busy_notice", true);
      return { res: null, error: { kind: "busy", message: "busy" } };
    }
    let error: SlideTextError | null = null;
    const call = (host: SlideHost, base: string) => host.createText(slide, spec, text, base);
    const res = await write(call, (e) => {
      error = slideTextErrorOf(e);
      if (error.kind !== "refused") return false;
      if (error.reason !== "noChange") notify(refusalKey(error.reason), true);
      return true;
    });
    if (res?.revisionId) {
      undoStack.value.push({ ops: [], call, revisionId: res.revisionId, before });
      if (undoStack.value.length > UNDO_LIMIT) undoStack.value.shift();
      redoStack.value = [];
    }
    return { res, error: res ? null : error };
  }

  /**
   * Writes one per-slide edit as one undo step; waits for its turn. `before[0]` is its slide, which
   * is followed until then. True when written; a refusal shows the usual notice and is passed to
   * `onFail`, whose caller then keeps what was not written.
   */
  async function runObject(call: ObjectCall, before: number[], onDone?: (res: SlideObjectResult) => void, onFail?: (e: SlideTextError) => void, turn: ObjectTurn = {}): Promise<boolean> {
    if (!turn.follows) waits.moves();
    if (!turn.follows && !turn.between) waits.typed();
    const place = { slide: before[0] ?? 0 } as { slide: number | null };
    const change: SlideChange = { slide: (before[0] ?? 0) + 1, place: turn.follows };
    let already = false;
    const failed = onFail ?? ((e: SlideTextError) => void (already = e.kind === "refused" && e.reason === "noChange"));
    const lost = () => {
      if (!onFail) notify("canvas_edit_conflict", true);
      failed(conflict);
      return false;
    };
    const job = () => {
      const slide = place.slide;
      if (turn.follows) return writeObject((host, base) => call(host, base, (slide ?? 0) + 1), before, onDone, failed);
      if (slide === null) return Promise.resolve(lost());
      change.slide = slide + 1;
      return writeObject((host, base) => call(host, base, slide + 1), before.length ? [slide, ...before.slice(1)] : before, onDone, failed);
    };
    places.add(place);
    if (!onFail) changes.open.add(change);
    try {
      const ok = await inTurn(job, turn.follows ? undefined : lost);
      if (!ok && !already && !onFail) changes.refused?.push(change);
      return ok;
    } finally {
      changes.open.delete(change);
      places.delete(place);
    }
  }

  async function writeObject(call: (host: SlideHost, base: string) => Promise<SlideObjectResult>, before: number[], onDone: ((res: SlideObjectResult) => void) | undefined, onFail: (e: SlideTextError) => void): Promise<boolean> {
    if (!editable.value) return false;
    if (readOnly.value) {
      notify("canvas_edit_busy_notice", true);
      onFail({ kind: "busy", message: "busy" });
      return false;
    }
    const res = await write(call, (e) => (onFail(slideTextErrorOf(e)), false));
    if (res?.revisionId) {
      undoStack.value.push({ ops: [], call, revisionId: res.revisionId, before });
      if (undoStack.value.length > UNDO_LIMIT) undoStack.value.shift();
      redoStack.value = [];
    }
    if (res) onDone?.(res);
    return !!res;
  }

  /** Runs one action (`before`: the selection to restore on undo); true when written. */
  async function run(ops: SlideEditOp[], before: number[], record = true): Promise<boolean> {
    if (!ops.length) return false;
    // Its places are those of the slides as shown: behind an edit that may change them it is not taken.
    if (!editable.value || arranging || steps.value) return false;
    arranging = true;
    try {
      first();
      return await asChange(before, () =>
        inTurn(
          () => writeSlides(ops, before, record),
          () => (notify("canvas_edit_conflict", true), refuse(before)),
        ),
      );
    } finally {
      arranging = false;
    }
  }

  async function writeSlides(ops: SlideEditOp[], before: number[], record: boolean): Promise<boolean> {
    if (readOnly.value) {
      notify("canvas_edit_busy_notice", true);
      return refuse(before);
    }
    const moved = arranged(ops, o.layout()?.slides.length ?? 0);
    const res = await write((host, base) => host.editSlides(ops, base), undefined, moved.to);
    if (!res) return refuse(before);
    o.select(res.selected.map((s) => s - 1));
    if (record && res.revisionId) {
      undoStack.value.push({ ops, revisionId: res.revisionId, before, moved });
      if (undoStack.value.length > UNDO_LIMIT) undoStack.value.shift();
      redoStack.value = [];
    }
    return true;
  }

  /** `edit` shows the slides of its step, unless the person has gone to a slide since the undo or redo was asked for. */
  async function inStep(edit: (show: (step: SlideEditStep, slides: number[]) => void) => Promise<boolean>): Promise<boolean> {
    const chosen = o.chosen();
    // Where the slides themselves move, the places of before are no longer theirs.
    const show = (step: SlideEditStep, slides: number[]) => {
      if (step.moved || o.chosen() === chosen) o.select(slides);
    };
    steps.value++;
    try {
      first();
      return await asChange(undoStack.value[undoStack.value.length - 1]?.before ?? [], () => inTurn(() => edit(show)));
    } finally {
      steps.value--;
    }
  }
  const undo = () => inStep(takeBack);
  const redo = () => inStep(doAgain);

  async function takeBack(show: (step: SlideEditStep, slides: number[]) => void): Promise<boolean> {
    const step = undoStack.value[undoStack.value.length - 1];
    if (!step || readOnly.value) return false;
    const res = await write((host, base) => host.revert(step.revisionId, base), undefined, step.moved?.back);
    if (!res) return refuse(step.before);
    undoStack.value.pop();
    redoStack.value.push(step);
    show(step, step.before);
    notify("canvas_edit_undone");
    return true;
  }

  async function doAgain(show: (step: SlideEditStep, slides: number[]) => void): Promise<boolean> {
    const step = redoStack.value[redoStack.value.length - 1];
    if (!step || readOnly.value) return false;
    const t = step.text;
    const res = step.call
      ? await write(step.call)
      : t
      ? await write((host, base) => host.editText(t.slide, t.shape, t.para, t.text, base, ...atOf(t)))
      : await write((host, base) => host.editSlides(step.ops, base), undefined, step.moved?.to);
    if (!res) return refuse(step.before);
    redoStack.value.pop();
    undoStack.value.push({ ...step, revisionId: res.revisionId ?? step.revisionId });
    show(step, "selected" in res && Array.isArray(res.selected) ? (res.selected as number[]).map((s) => s - 1) : step.before);
    notify("canvas_edit_redone");
    return true;
  }

  onBeforeUnmount(() => {
    if (noticeTimer) clearTimeout(noticeTimer);
    if (busyTimer) clearTimeout(busyTimer);
    if (pptTimer) clearTimeout(pptTimer);
  });

  return { changes, stepping: () => steps.value > 0, asked: () => asked, before: (w: typeof waits) => void (waits = w), isPpt, pptRefused, pptRefusedText, saving, isOwn: (v: string) => own.has(v), moved, lasting, typed, writeText, writeCreate, runObject, undoStack, redoStack, notice, editable, locked, readOnly, canEdit, fileBusy, notify, run, undo, redo, clearHistory };
}
