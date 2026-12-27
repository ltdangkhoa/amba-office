/**
 * The file side of text editing in the Word page view: writes a
 * body paragraph's text (`docx_edit_paragraph`: only the changed part of the runs, formatting
 * kept), splits a paragraph at the caret (`docx_split_paragraph`, Enter) and joins two
 * (`docx_merge_paragraphs`, Backspace/Delete at a paragraph's edge); each goes through the
 * host's edit flow (busy check, version check, gate, revision, atomic write).
 * After a write the pages are laid out again and the caret is placed at its paragraph and
 * offset once the new version is painted (`pendingCaret`, `useWordEditView`).
 *
 * As the spreadsheet editor (`useCanvasEditor`) the file is the truth: the client keeps only
 * the session's undo/redo steps, and ⌘Z / ⌘⇧Z write the other side back through the same
 * commands (a text step its previous text, a split a join, a join a split). A file another writer is
 * writing (`useFileBusy`), or one the host shows read-only, is never written.
 *
 * Breaks and selections across paragraphs are removed by `docx_delete_break` and
 * `docx_delete_range`; their undo writes the edit's revision snapshot back while the file is
 * still exactly the edit's result (`docx_revert_owner_edit`, byte-exact), else puts only the
 * paragraphs back from that snapshot (`docx_restore_paragraphs`); their redo removes them again.
 *
 * `check` runs `docx_check_paragraph` (the edit's own rules, read-only; cached per file,
 * version, paragraph and text), so typing in a paragraph the edit would refuse is refused at
 * once and nothing is typed in vain. The typing itself is `useWordTyping`.
 * A paragraph holding a tracked change is refused at once (accept or reject first).
 *
 * Accept and reject of tracked changes (`docx_review_changes`) are steps too: their
 * undo writes the file back to the snapshot before them (`docx_revert_owner_edit`), their redo
 * reviews the same changes again. A file written by another program since makes that undo a
 * conflict, which drops the undo steps as for every step. Format bar actions (`docx_format`)
 * are undone and redone the same way. Once the pages show such a file, a redo is
 * refused (`word_step_foreign`) and stays for later; only a text step that finds its own text there runs.
 */
import { computed, onBeforeUnmount, ref, shallowRef, watch } from "vue";
import type { WordTextKey } from "./wordMessages";
import type { WordHost, WordPort } from "./port";
import type { DocxFormatChange, DocxHfType, DocxListAction, DocxPageLayout, DocxParagraphEditError, DocxParaTarget, DocxRange, DocxTypedText, DocxNewTable, DocxPastedTable, DocxSelectionEnd, DocxTableEdit, DocxPageSetup } from "./types";
import { addressOf, rangeAddress, storyAt, storyKey, targetArgs, type ParaAddress } from "./storyTarget";
import { logWordRefusal } from "./refusalLog";
import { stepsHold, wordHistory } from "./wordHistory";
import { caretAims } from "./caretAim";
import { placed, sendPlaced } from "./placedEdit";
import { ownTrail, textAfter, type MadeBy, type OwnChanges } from "./ownTrail";
import { caretAfterEdit, rangePlace, staysAt, wordSteps, type CaretPlace } from "./wordSteps";
import { pageBreakPut, pictureChange, removedRange, reviewed, tableChange, tableFilled, tablePut } from "./writeChanges";

export { caretAfterEdit, rangePlace, type CaretPlace };

export type { WordEditStep, WordImageEdit, WordSelectionEnd } from "./wordEditStep";
import type { WordEditStep, WordImageEdit, WordSelectionEnd } from "./wordEditStep";

/** The check's answer for one paragraph of one file version. */
export type CheckAnswer = { ok: true; links: [number, number][]; fields?: [number, number][] } | { ok: false; error: DocxParagraphEditError };

/** A caret to place once the layout of `version` is shown. */
export interface PendingCaret extends CaretPlace {
  version: string;
  /** What its paragraph says then, where the write tells it. */
  text?: string;
}

export interface WordEditorOptions {
  port: Pick<WordPort, "file" | "host" | "useBusy">;
  layout: () => DocxPageLayout | null;
  /** The host shows the file read-only. */
  readOnly: () => boolean;
  /** The view only shows the file: it takes no keys and says nothing about edits. */
  viewing?: boolean;
  /** The hint a read-only file answers a key with, once (default: the lock tip). */
  lockedNotice?: () => WordTextKey;
  /** True: the layout shown is that of the file as it is now. */
  reload: () => Promise<boolean | void> | boolean | void;
  /** The same for a write that needs the new layout itself, so also in a view going away, where `reload` does
   * nothing (default: `reload`). */
  layOut?: () => Promise<boolean>;
}

/** The versions of the file that follow one another by our own writes alone; another writer's
 * version starts a new line. */
export interface FileLine {
  latest?: string;
  before?: FileLine;
}

const UNDO_LIMIT = 100;
const NOTICE_MS = 4000;
/** Longest wait for the file to say whether a paragraph may be edited, ms: then it counts as busy. Typed text
 * goes on, and its write finds out. */
export const CHECK_LIMIT_MS = 3000;

/** The file's `answer`, or `late` when it takes longer than [`CHECK_LIMIT_MS`]. */
function inTime<T>(answer: Promise<T>, late: T): Promise<T> {
  let timer: ReturnType<typeof setTimeout>;
  const limit = new Promise<T>((r) => (timer = setTimeout(() => r(late), CHECK_LIMIT_MS)));
  return Promise.race([answer, limit]).finally(() => clearTimeout(timer));
}

import { errorOf, isDocRefusal } from "./editErrors";
import { refusalNotice, tocRefusalNotice } from "./refusalNotice";
import type { HeldBar } from "./typingHeld";
import type { Tried } from "./useWordList";
export { errorOf, isDocRefusal };

/** Checked paragraphs remembered (file, version and paragraph). */
const CHECK_CACHE = 200;

export function useWordEditor(o: WordEditorOptions) {
  const saving = ref(false);
  /** The writes on their way (⌘Z waits for them). */
  let writes: Promise<unknown> = Promise.resolve();
  let writing = 0;
  /** An undo step of a group with more steps to write: its pages are laid out after the last. */
  let holdLayout = false;
  const pendingCaret = shallowRef<PendingCaret | null>(null);
  const docRefused = ref(false);
  /** Why the last write was refused; null for one that was not sent. */
  let refusal: DocxParagraphEditError | null = null;
  /** Typed text the file refused, for the bar that offers it (set by `useWordTyping`). */
  const held = shallowRef<HeldBar | null>(null);
  const notice = shallowRef<{ text: WordTextKey; params?: Record<string, string>; warn: boolean; tip?: WordTextKey } | null>(null);
  /** A text write whose new layout was not asked for yet (typing goes on). */
  let relayoutDue = false;
  /** Versions our own writes have left behind, and the newest one written. */
  const ownBehind = new Set<string>();
  /** Every version our writes made: any other one is someone else's (`useCaretFollow`). */
  const ours = new Set<string>();
  let ownLatest: string | null = null;
  const trail = ownTrail();
  watch(o.layout, (l) => l && !l.partial && trail.saw(l.fileVersion, l.paragraphCount, l.stories?.length ?? 0, !!l.markup, l.storyBase), { immediate: true, flush: "sync" });
  /** The undo token of the write that is made again. */
  let redoing: string | undefined;
  /** A step is being made again: a file somebody else changed refuses it, the steps stay. */
  let remaking = false;
  /** An undo or a redo writes: its places are its step's, not those of the pages shown. */
  let stepping = false;
  /** The place of every key and write (`caretAim`). */
  const aims = caretAims(pendingCaret);
  /** Whether the caret was put elsewhere, since the text now being written was typed (set by `useWordTyping`). */
  let typedAway: () => boolean = () => false;
  let line: FileLine = {};
  const checks = new Map<string, CheckAnswer>();
  const checking = new Map<string, Promise<CheckAnswer>>();
  let noticeTimer: ReturnType<typeof setTimeout> | null = null;

  const fileBusy = o.port.useBusy();
  const editable = computed(() => !o.viewing && o.port.file.has() && /\.(docx|docm|doc)$/i.test(o.port.file.name()));
  /** The host locks the file: not a busy file, never lifted. */
  const locked = computed(() => o.readOnly());
  const readOnly = computed(() => locked.value || fileBusy.busy.value);
  const canEdit = computed(() => editable.value && !readOnly.value);

  /** A locked file shows its hint once, in place of the busy notice (the lock badge says the rest). */
  let lockHinted = false;

  function notify(text: WordTextKey, warn = false, params?: Record<string, string>, tip?: WordTextKey) {
    if (locked.value && text === "canvas_edit_busy_notice") {
      if (lockHinted) return;
      lockHinted = true;
      text = o.lockedNotice?.() ?? "office_locked_tip";
      warn = false;
    }
    notice.value = { text, params, warn, tip };
    if (warn) logWordRefusal({ key: text });
    if (noticeTimer) clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => (notice.value = null), NOTICE_MS);
  }

  /** Whether an action is refused at once, which is said: the file is locked, or a kept text takes no more keys. Any
   * other waits for a busy file in the input queue, with the keys around it (`useWordTyping.exclusive`). */
  function refuses(): boolean {
    if (!editable.value) return true;
    if (!locked.value && held.value?.writer.value !== "paused") return false;
    notify("canvas_edit_busy_notice", true);
    return true;
  }

  /** The version the next write is based on: our newest write while the shown layout is one
   * our writes have left behind (its reload has not landed yet), else the layout's. */
  function baseVersion(): string | undefined {
    const layout = o.layout()?.fileVersion;
    if (ownLatest && layout !== undefined && ownBehind.has(layout)) return ownLatest;
    ownBehind.clear();
    ownLatest = null;
    return layout;
  }

  /** The line of the version the next write is based on. */
  function fileLine(): FileLine {
    const v = baseVersion();
    if (v === undefined || v === line.latest) return line;
    const before = line;
    delete before.before;
    line = before.latest === undefined ? Object.assign(before, { latest: v }) : { latest: v, before };
    return line;
  }

  /** File versions our writes have produced or left behind (a reload may still show them). */
  function ownVersions(): string[] {
    return [...ownBehind, ...(ownLatest ? [ownLatest] : [])];
  }

  /** Whether the shown layout is the file's newest version as far as we know. */
  function layoutCurrent(): boolean {
    return baseVersion() === o.layout()?.fileVersion;
  }

  /** Shows why the file refused (check or write); a conflict reloads and drops the undo steps. */
  function showError(err: DocxParagraphEditError, join = false) {
    // A `.doc` edit refused: the notice, and the viewer's "save a .docx copy".
    if (isDocRefusal(err)) return ((docRefused.value = true), notify("word_legacy_notice", true, undefined, "word_legacy_tip"));
    if (err.kind === "conflict") {
      if (!remaking) history.clear();
      ownBehind.clear();
      ownLatest = null;
      checks.clear();
      notify(remaking ? "word_step_foreign" : "canvas_edit_conflict", true);
      void o.reload();
    } else if (err.kind === "busy") {
      notify("canvas_edit_busy_notice", true);
    } else if (err.kind === "refused") {
      if (err.reason === "noChange") return;
      logWordRefusal({ reason: err.reason, detail: err.detail ?? (err.message || undefined) });
      const n = refusalNotice(err.reason, join, /\.doc$/i.test(o.port.file.name()));
      if (n.doc) docRefused.value = true;
      notify(n.text, true, undefined, n.tip);
    } else {
      notify("canvas_edit_failed", true, { error: err.message });
    }
  }

  function remember(key: string, a: CheckAnswer) {
    checks.delete(key);
    checks.set(key, a);
    if (checks.size > CHECK_CACHE) checks.delete(checks.keys().next().value as string);
  }

  /** The file's answer whether `paragraph`, read as `text`, may be edited (cached). */
  function check(paragraph: number, text: string): Promise<CheckAnswer> {
    const host = o.port.host();
    const base = baseVersion();
    if (!host || !base) return Promise.resolve({ ok: false, error: { kind: "refused", reason: "unsupported", message: "", detail: "no-file-version" } });
    // The text read is part of the key: right after a write the layout may still show the
    // paragraph's old text, and that answer must not stick once the new layout lands.
    const key = `${o.port.file.key()}\n${base}\n${paragraph}\n${text}`;
    const cached = checks.get(key);
    if (cached) return Promise.resolve(cached);
    const running = checking.get(key);
    if (running) return running;
    const at = addressOf(o.layout(), paragraph);
    const asked = host.checkParagraph(at.paragraph, text, base, ...targetArgs(at))
      .then(
        (r): CheckAnswer => ({ ok: true, links: r.links, fields: r.fields ?? [] }),
        (e): CheckAnswer => ({ ok: false, error: errorOf(e) }),
      )
      .then((a) => {
        checking.delete(key);
        // Only the file's own answers hold for this version; busy and failures are retried.
        if (a.ok || a.error.kind === "refused") remember(key, a);
        return a;
      });
    // Until the file has answered it is not asked again, and nobody waits a second time. The late answer
    // is only remembered for this version.
    const job = inTime<CheckAnswer>(asked, { ok: false, error: { kind: "busy", message: "" } });
    checking.set(key, job);
    return job;
  }

  /** The cached answer, without asking (undefined when unknown). */
  function checked(paragraph: number, text: string): CheckAnswer | undefined {
    const base = baseVersion();
    return base ? checks.get(`${o.port.file.key()}\n${base}\n${paragraph}\n${text}`) : undefined;
  }

  /** Runs one write; null when refused (the reason is shown, unless `quiet` takes the error). `change`:
   * what the write did to the paragraphs (`pages`: those it was asked for on, when shown); `undoes`: the
   * token of the write it takes back. The caret goes where it leaves it as long as the user has not
   * put it elsewhere since the write was asked for; what else was asked for there goes on from it. */
  async function runNow<T extends { fileVersion: string }>(
    call: (host: WordHost, base: string) => Promise<T>,
    caret: (r: T) => CaretPlace | null,
    join = false,
    deferLayout = false,
    quiet?: (err: DocxParagraphEditError) => boolean,
    change?: (r: T, pages: DocxPageLayout | null) => OwnChanges,
    undoes?: string,
  ): Promise<T | null> {
    const by: MadeBy = { undoes, redoes: redoing };
    refusal = null;
    if (locked.value) return null;
    const host = o.port.host();
    const base = baseVersion();
    if (!host || !base) {
      notify("canvas_edit_failed", true, { error: "no file version" });
      return null;
    }
    fileLine();
    const aim = aims.who();
    const shown = o.layout();
    const pages = shown?.fileVersion === base ? shown : null;
    writing++;
    saving.value = true;
    const job = sendPlaced({ layout: o.layout, reload: o.layOut ?? o.reload }, host, call, base, stepping ? null : pages);
    writes = Promise.allSettled([writes, job]);
    try {
      const res = await job;
      const layout = o.layout()?.fileVersion;
      if (layout !== undefined) ownBehind.add(layout);
      ownBehind.add(base);
      ownLatest = res.fileVersion;
      ours.add(res.fileVersion);
      const revision = (res as { revisionId?: string | null }).revisionId;
      const changes = trail.add(res.fileVersion, base, change?.(res, pages) ?? null, { ...by, revision });
      // Its pages may have come before this answer: they were ours, not someone else's.
      if (line.latest === res.fileVersion && line.before?.latest === base) line = line.before;
      if (line.latest === base) line.latest = res.fileVersion;
      // The file changed: answers checked against older versions are no longer looked at.
      checks.clear();
      const place = aims.current(aim) && typedAway() ? null : caret(res);
      if (!aims.current(aim)) pendingCaret.value = null;
      aims.put(place && { ...place, version: res.fileVersion, text: textAfter(changes, place.paragraph) }, aim);
      relayoutDue = deferLayout || holdLayout;
      if (!relayoutDue) void o.reload();
      return res;
    } catch (e) {
      const err = errorOf(e);
      refusal = err;
      if (quiet?.(err)) return null;
      // The file is our own last write but no longer what that edit wrote (an undo whose later
      // steps were undone by other bytes): nothing changed on disk, so the history stays.
      if (err.kind === "conflict" && err.currentVersion === base) notify("word_type_undo_unavailable", true);
      else showError(err, join);
      return null;
    } finally {
      saving.value = --writing > 0;
    }
  }

  /** How the writes of an action wait for a busy file (`waiting`); null: they are refused at once. */
  let waits: Tried | null = null;
  function run<T extends { fileVersion: string }>(...a: Parameters<typeof runNow<T>>): Promise<T | null> {
    return waits ? waits(() => runNow<T>(...a)) : runNow<T>(...a);
  }
  /** Runs `job`, the one action the input queue is at; its writes wait as `tried` does. */
  async function waiting(tried: Tried, job: () => Promise<unknown>): Promise<unknown> {
    waits = tried;
    try {
      return await job();
    } finally {
      waits = null;
    }
  }

  /** Writes one paragraph's text, the caret then at `caret` (default: after the change; null: not moved;
   * a function: asked when done). With `deferLayout` pages wait for `relayout()`. */
  /** Takes a text edit refused as a note (a deletion over a note reference); true when taken. */
  let noteRefused: ((paragraph: number, expected: string, text: string) => boolean) | null = null;
  let noteTaken = 0; // writes the note handler took: its typing session keeps drawing
  const writeText = (paragraph: number, expected: string, text: string, caret?: number | null | (() => number | null), deferLayout = false, typedAt?: number, burst?: string, address?: ParaAddress) =>
    run(
      placed([paragraph], (host, base) => {
        const at = address ?? addressOf(o.layout(), paragraph);
        // `typedAt`: typed text takes the format before it; `burst`: one revision.
        if (typedAt !== undefined || burst) return host.editParagraph(at.paragraph, expected, text, base, at.target, typedAt, burst);
        return host.editParagraph(at.paragraph, expected, text, base, ...targetArgs(at));
      }),
      () => {
        const at = typeof caret === "function" ? caret() : caret;
        return at === null ? null : { paragraph, offset: at ?? caretAfterEdit(expected, text) };
      },
      false,
      deferLayout,
      (err) => err.kind === "refused" && err.reason === "note" && !!noteRefused?.(paragraph, expected, text) && ++noteTaken > 0,
      (r) => ({ kind: "text", paragraph, text: r.text, was: expected }),
    );

  /** Lays the pages out again when a deferred write asked for it. */
  function relayout(): Promise<unknown> {
    if (!relayoutDue) return Promise.resolve();
    relayoutDue = false;
    return Promise.resolve(o.reload());
  }

  /** Splits a paragraph at code point `at`; the caret then starts the second part. With
   * `typed`, its text typed since `expected` is written in the same edit. `address`: known
   * better than from the pages shown (`Session.story`), as for `writeText`. */
  const writeSplit = (paragraph: number, expected: string, at: number, typed?: DocxTypedText, address?: ParaAddress) =>
    run(
      placed([paragraph], (host, base) => {
        const a = address ?? addressOf(o.layout(), paragraph);
        if (typed) return host.splitParagraph(a.paragraph, expected, at, base, a.target, typed);
        return host.splitParagraph(a.paragraph, expected, at, base, ...targetArgs(a));
      }),
      () => ({ paragraph: paragraph + 1, offset: 0 }),
      false,
      false,
      undefined,
      (r) => ({ kind: "split", paragraph, first: r.first, second: r.second }),
    );

  /** Joins `paragraph + 1` into `paragraph`; the caret then at the junction. `address`: of
   * `paragraph`, as for `writeSplit`, from a session that has the next one in the same story. */
  const writeMerge = (paragraph: number, first: string, second: string, address?: ParaAddress) => {
    // Never across parts or text boxes: a header's last paragraph has no neighbour to join, and
    // nothing in a story comes before its first.
    if (address ? address.paragraph < 0 : storyKey(o.layout(), paragraph) !== storyKey(o.layout(), paragraph + 1)) {
      notify("word_type_join_edge", true);
      return Promise.resolve(null);
    }
    return run(
      placed([paragraph, paragraph + 1], (host, base) => {
        const a = address ?? addressOf(o.layout(), paragraph);
        return host.mergeParagraphs(a.paragraph, first, second, base, ...targetArgs(a));
      }),
      (r) => ({ paragraph, offset: r.junction }),
      true,
      false,
      undefined,
      (r) => ({ kind: "merge", paragraph, text: r.text, junction: r.junction }),
    );
  };

  /** Accepts or rejects tracked changes; the result's revision undoes it. */
  const writeReview = (action: "accept" | "reject", ids: string[] | "all") =>
    run(
      (host, base) => host.reviewChanges(action, ids, base),
      () => null,
      false,
      false,
      undefined,
      (_, pages) => reviewed(pages, action, ids),
    );

  /** Puts the file back as it was before our write `revisionId`; the caret then at `caret`
   * (default: not moved). `change`: what that does to the paragraphs, where it is known. */
  const writeRevert = (revisionId: string, caret: CaretPlace | null = null, change: OwnChanges = null) =>
    run(
      (host, base) => host.revert(revisionId, base),
      () => caret,
      false,
      false,
      undefined,
      () => change,
      revisionId,
    );

  /** Formats a selection (or the paragraph at a caret) from the format bar. The
   * caret or selection `keep` is placed again on the new layout by its paragraph offsets: a
   * format that rewraps the text keeps the same characters selected. `address`: of its one paragraph, as for
   * `writeText`, in the write chain, where another write follows and lays the pages out. */
  const writeFormat = (range: DocxRange, action: DocxFormatChange, keep?: DocxRange, address?: ParaAddress, deferLayout = false) =>
    run(
      placed([range.from, range.to], (host, base) => {
        const a = address ? { range: { ...range, from: address.paragraph, to: address.paragraph }, target: address.target } : rangeAddress(o.layout(), range);
        if (!a) return Promise.reject({ kind: "refused", reason: "unsupported", message: "", detail: "range-not-addressable" });
        return host.format(a.range, action, base, ...targetArgs(a));
      }),
      () => (keep ? rangePlace(keep) : action.list ? staysAt(range) : null),
      false,
      deferLayout,
      undefined,
      () => [],
    );

  /** A list action on a paragraph range; the caret and selection stay where they are. */
  const writeList = (range: DocxRange, action: DocxListAction) =>
    run(
      placed([range.from, range.to], (host, base) => {
        const a = rangeAddress(o.layout(), range);
        if (!a) return Promise.reject({ kind: "refused", reason: "unsupported", message: "", detail: "range-not-addressable" });
        return host.list(a.range, action, base, ...targetArgs(a));
      }),
      () => staysAt(range),
      false,
      false,
      undefined,
      () => [],
    );

  /** A default header or footer for `section` (1-based) of a file that has none; the caret is
   * placed by the caller once the new layout shows the part. */
  const writeHeaderFooter = (hfKind: "header" | "footer", section?: number, hfType?: DocxHfType) =>
    run(
      (host, base) => host.createHeaderFooter(hfKind, section, base, hfType),
      () => null,
      false,
      false,
      (err) => {
        if (err.kind !== "refused" || err.detail !== "even-pages-off") return false;
        notify("whf_even_off", true);
        return true;
      },
      () => ({ kind: "beside" }),
    );

  /** Turns "different first page" of `section` on or off. */
  const writeTitlePage = (section: number | undefined, on: boolean) =>
    run(
      (host, base) => host.setTitlePage(section, on, base),
      () => null,
      false,
      false,
      undefined,
      () => ({ kind: "beside" }),
    );

  /** One picture edit. An insert puts the picture in its own paragraph and the caret at the
   * start of the paragraph after it, so typing goes on there; resize and remove leave the caret. */
  const writeImage = (edit: WordImageEdit) =>
    run(
      placed([edit.paragraph], async (host, base) => {
        // A picture in a header or footer is addressed inside its part; the result's paragraph
        // indexes come back in the layout's ids (the same shift: a part's paragraphs are consecutive).
        const a = addressOf(o.layout(), edit.paragraph);
        const shift = edit.paragraph - a.paragraph;
        const none = { paragraph: edit.paragraph, caretParagraph: -1 };
        if (edit.op === "insert") {
          const r = await host.insertImage(a.paragraph, edit.offset, edit.expected, edit.path ? { imagePath: edit.path } : { bytes: edit.bytes ?? [] }, base, ...targetArgs(a));
          return { ...r, paragraph: r.paragraph + shift, caretParagraph: r.caretParagraph + shift };
        }
        if (edit.op === "resize") return { ...(await host.resizeImage(a.paragraph, edit.expected, edit.index, edit.widthPt, base, ...targetArgs(a))), index: edit.index, ...none };
        return { ...(await host.removeImage(a.paragraph, edit.expected, edit.index, base, ...targetArgs(a))), index: edit.index, ...none };
      }),
      (r) => (edit.op === "insert" ? { paragraph: r.caretParagraph, offset: 0 } : null),
      false,
      false,
      undefined,
      () => pictureChange(edit),
    );

  /** One table edit; the caret is left to the caller (it needs the new layout). */
  const writeTable = (edit: DocxTableEdit, target?: DocxParaTarget) =>
    run(
      (host, base) => host.editTable(edit, base, ...(target ? [target] : [])),
      () => null,
      false,
      false,
      undefined,
      (_, pages) => tableChange(pages, edit, target),
    );

  /** Page setup from the dialog; the pages are laid out again. */
  const writePageSetup = (setup: DocxPageSetup) =>
    run(
      (host, base) => host.setPageSetup(setup, base),
      () => null,
      false,
      false,
      undefined,
      () => [],
    );

  /** The table of contents refusals (update and insert) are shown with the table of contents tip. */
  const tocRefusal = (err: DocxParagraphEditError) => {
    if (err.kind !== "refused") return false;
    notify(tocRefusalNotice(err.reason), true, undefined, "word_toc_refused_tip");
    return true;
  };

  const writeUpdateToc = () => run((host, base) => host.updateToc(base), () => null, false, false, tocRefusal);

  /** A new table at `offset` of `paragraph` (read as `expected`); the caret goes into its first cell. With `to`
   * (the selection's end) the selected text is removed first, in the same write. In a header or footer the
   * paragraph is addressed inside its part, the result shifted back. */
  const writeNewTable = (paragraph: number, expected: string, offset: number, table: DocxNewTable, to?: WordSelectionEnd) =>
    run(
      placed(to ? [paragraph, to.paragraph] : [paragraph], async (host, base) => {
        const a = addressOf(o.layout(), paragraph);
        const shift = paragraph - a.paragraph;
        let end: DocxSelectionEnd | undefined;
        if (to) {
          if (storyKey(o.layout(), to.paragraph) !== storyKey(o.layout(), paragraph)) return Promise.reject({ kind: "refused", reason: "unsupported", message: "", detail: "table-end-in-other-story" });
          end = { para: to.paragraph - shift, offset: to.offset, expected: to.expected };
        }
        const r = await host.insertTable(a.paragraph, offset, expected, table, base, a.target, end);
        return { ...r, caretParagraph: r.caretParagraph + shift };
      }),
      (r) => ({ paragraph: r.caretParagraph, offset: 0 }),
      false,
      false,
      undefined,
      (r) => tablePut(paragraph, expected, offset, table, to, r.caretParagraph),
    );

  /** A range pasted into table `table` from cell (`row`, `col`); the caret is left to the caller (it needs the new layout). */
  const writeFillTable = (table: number, row: number, col: number, pasted: DocxPastedTable, target?: DocxParaTarget) =>
    run(
      (host, base) => host.pasteCells(table, row, col, pasted, base, ...(target ? [target] : [])),
      () => null,
      false,
      false,
      undefined,
      (_, pages) => tableFilled(pages, table, row, col, pasted, target),
    );

  /** A page break at `offset` of `paragraph` (read as `expected`); the caret then starts the paragraph after it. */
  const writePageBreak = (paragraph: number, expected: string, offset: number) =>
    run(
      placed([paragraph], (host, base) => host.insertPageBreak(paragraph, expected, offset, base)),
      (r) => ({ paragraph: r.caretParagraph, offset: 0 }),
      false,
      false,
      undefined,
      () => pageBreakPut(paragraph, expected, offset),
    );

  /** Removes the break at code point `at` of `paragraph` (read as `expected`); the caret
   * stays where the break was (the next paragraph's start when its paragraph is dropped), or
   * goes where `caret` says once the write is done. */
  const writeBreak = (paragraph: number, expected: string, at: number, drop: boolean, caret?: () => { paragraph: number; offset: number } | null) =>
    run(
      placed([paragraph], (host, base) => host.deleteBreak(paragraph, expected, at, drop, base)),
      () => (caret ? caret() : { paragraph, offset: drop ? 0 : at }),
      true,
      false,
      undefined,
      (r) => (drop ? { kind: "merge", paragraph, text: r.text, junction: 0 } : []),
    );

  /** A selection across paragraphs is removed in the body only: headers and boxes take text edits. */
  const inStory = (range: DocxRange) => !!storyAt(o.layout(), range.from) || !!storyAt(o.layout(), range.to);
  function refuseStoryRange(): Promise<null> {
    notify("word_type_range_refused", true);
    return Promise.resolve(null);
  }

  /** Removes a selection across paragraphs; the caret then at the junction. */
  const writeRange = (range: DocxRange) =>
    inStory(range) ? refuseStoryRange() : run(
      placed([range.from, range.to], (host, base) => host.deleteRange(range, base)),
      (r) => ({ paragraph: range.from, offset: r.junction }),
      true,
      false,
      undefined,
      (r) => removedRange(range, r.text),
    );

  /** Read-only: whether the selection may be removed (the refusal is shown). A file that is
   * busy, was changed or does not say in time is no refusal: the write is sent and finds out. */
  async function checkRange(range: DocxRange): Promise<boolean> {
    if (inStory(range)) return (await refuseStoryRange()) !== null;
    const host = o.port.host();
    const base = baseVersion();
    if (!host || !base) return false;
    try {
      return await inTime(host.checkRange(range, base).then(() => true), true);
    } catch (e) {
      const err = errorOf(e);
      if (err.kind === "conflict" || err.kind === "busy") return true;
      if (err.kind === "refused" && err.reason === "unsupported") {
        logWordRefusal({ reason: err.reason, detail: err.detail });
        notify("word_type_range_refused", true);
      }
      else showError(err);
      return false;
    }
  }

  /** Runs `write`, which makes the write with the undo token `revision` again. */
  function again<T>(revision: string, write: () => T): T {
    redoing = revision;
    try {
      return write();
    } finally {
      redoing = undefined;
    }
  }

  const apply = wordSteps({ run, again, notify, writeText, writeSplit, writeMerge, writeReview, writeRevert, writeFormat, writeList, writeHeaderFooter, writeTitlePage, writeImage, writeTable, writePageSetup, writeUpdateToc, writeNewTable, writeFillTable, writePageBreak, writeBreak, writeRange });
  const history = wordHistory<WordEditStep>({
    apply: async (step, forward, more) => {
      holdLayout = more;
      remaking = forward;
      stepping = true;
      try {
        const ok = await apply(step, forward);
        // The group stops here: lay out what its earlier steps wrote.
        if (!ok && relayoutDue) void relayout();
        return ok;
      } finally {
        holdLayout = remaking = stepping = false;
      }
    },
    settled,
    blocked: () => locked.value,
    done: (forward) => notify(forward ? "canvas_edit_redone" : "canvas_edit_undone"),
    line: fileLine,
    foreign: (steps, forward) => stepsHold(layoutCurrent() ? (o.layout() ?? null) : null, steps, forward) || (notify("word_step_foreign", true), false),
    limit: UNDO_LIMIT,
  });

  /** The writes on their way are answered. */
  async function settled() {
    while (saving.value) await writes;
  }

  /** Forgets everything that belongs to the file shown: another one is. Text typed is the typing's
   * (`useWordTyping.reset`); the viewer calls both, when the file changes and nowhere else. */
  function reset() {
    relayoutDue = false;
    refusal = null;
    line = {};
    ours.clear();
    history.clear();
    pendingCaret.value = null;
    checks.clear();
    ownBehind.clear();
    ownLatest = null;
    trail.clear();
    aims.reset();
  }

  onBeforeUnmount(() => {
    if (noticeTimer) clearTimeout(noticeTimer);
  });

  return {
    saving,
    docRefused,
    refusal: () => refusal,
    settled,
    held,
    undoStack: history.undoStack,
    redoStack: history.redoStack,
    pendingCaret,
    aims,
    onTypedAway: (fn: typeof typedAway) => (typedAway = fn),
    follow: trail.follow,
    /** Only the user's own writes lie between the pages `was` and `l`: nobody else's text is in `l`. */
    onlyOwn: (was: DocxPageLayout | null, l: DocxPageLayout | null) => !!was && !!l && (was === l || trail.only(was.fileVersion, l.fileVersion)),
    /** The pages shown have the file's paragraphs and letters: only how they look is out of date. */
    linesHold: () => {
      const [shown, latest] = [o.layout()?.fileVersion, baseVersion()];
      return !!shown && !!latest && !saving.value && trail.unchanged(shown, latest);
    },
    notice,
    editable,
    locked,
    readOnly,
    canEdit,
    fileBusy,
    waiting,
    refuses,
    notify,
    showError,
    check,
    checked,
    baseVersion,
    layoutCurrent,
    relayout,
    relayoutDue: () => relayoutDue,
    ownVersions,
    ours: (version: string) => ours.has(version),
    line: fileLine,
    writeText,
    writeSplit,
    writeMerge,
    writeReview,
    writeFormat,
    writeList,
    writeImage,
    writeTable,
    writeNewTable,
    writeFillTable,
    writeTitlePage,
    writePageBreak,
    writePageSetup,
    writeUpdateToc,
    tocRefusal,
    writeHeaderFooter,
    writeBreak,
    writeRange,
    /** One write of a feature module (`useWordNotes`): its result, or null when refused (shown). */
    writeOwner: run,
    onNoteRefused: (fn: typeof noteRefused) => (noteRefused = fn),
    noteTaken: () => noteTaken,
    checkRange,
    push: history.push,
    reset,
    undo: history.undo,
    redo: history.redo,
  };
}
