/**
 * The Word page view's format bar: the shared `OfficeFormatBar`
 * fed by the Word adapter (`wordFormatAdapter.ts`).
 *
 * - Readout: the format at the caret or over the selection, read by Rust (`docx_run_format`)
 *   when the caret, the selection or the file version changes; an action patches it at once.
 * - Writes: one `docx_format` write per action (`useWordEditor.writeFormat`: conflict,
 *   busy and refusals shown there; the pages are laid out again). They run in the typing queue
 *   (`typing.exclusive`) once what was typed is written. One undo step each: undo restores the
 *   revision snapshot (`docx_revert_owner_edit`), redo runs the action again.
 * - A run format (bold, font, colour …) at a caret formats the word around it, as Word does.
 *   At a word's edge or in white space it is kept as a pending format (amba-office-vue's `pendingFormat`):
 *   the bar shows it, the next typed text gets it (written after the typing as one undo step)
 *   and moving the caret drops it. An empty paragraph's mark takes it directly. An action behind text typed
 *   under a pending format writes that one first and waits for the text typed next.
 * - Shortcuts: ⌘B, ⌘I, ⌘U (`officeKey`).
 * - The spacing menu's last entry opens the paragraph dialog (indents, `WordParagraphDialog`).
 */
import { computed, getCurrentInstance, onBeforeUnmount, ref, shallowRef, watch, type Ref } from "vue";
import type { WordTextKey } from "./wordMessages";
import { numbersOf } from "amba-office-render";
import { withShownSizes } from "../lib/shownSizes";
import { modKey, officeKey, pendingAfterMove, pendingWith, type FormatControl, type PendingFormat } from "../format-bar";
import type { WordPort } from "./port";
import type { DocxFormatChange, DocxFragmentInfo, DocxPageLayout, DocxRange, DocxRunFormat } from "./types";
import type { Aim } from "./caretAim";
import type { DocCaret } from "./caretNav";
import type { PageText } from "./pageText";
import { GONE, type Side } from "./ownTrail";
import { caretToOffset } from "./paraOffset";
import { rangeAddress, targetArgs, type ParaAddress } from "./storyTarget";
import { rangeSeen } from "./rangeSeen";
import type { TakenFormat } from "./typedFormat";
import { cpLength, cpSlice } from "./typingModel";
import type { useWordEditor } from "./useWordEditor";
import { paragraphTexts } from "./wordDoc";
import { INDENT_DIALOG, patched, RUN_IDS, wordAction, wordAround, wordControls } from "./wordFormatAdapter";

type Params = Record<string, string | number>;

/** How long the readout waits after the caret moved (key repeat stays cheap). */
export const READ_DELAY_MS = 80;
/** Idle time after typed text with a pending format before the format is written, ms. */
export const PENDING_COMMIT_MS = 450;

export interface WordFormatOptions {
  editor: ReturnType<typeof useWordEditor>;
  /** Runs a write once typing is written (`useWordTyping.exclusive`); `own` false: it belongs to the text typed;
   * `writes`: whether it would be an undo step. */
  exclusive: (job: () => Promise<unknown>, from?: Aim, own?: boolean, writes?: (typed: boolean) => boolean) => Promise<unknown>;
  /** The action the queue is at is asked for again on new pages (`useWordTyping.moved`). */
  moved?: () => boolean;
  port: Pick<WordPort, "file" | "host" | "locale">;
  layout: Ref<DocxPageLayout | null>;
  textOf: (page: number) => PageText | null;
  fragmentsOf: (page: number) => DocxFragmentInfo[];
  /** The page selection in document order (null when collapsed). */
  range: () => [DocCaret, DocCaret] | null;
  /** The pages that mark a selection between these carets (default: those between them). */
  pagesOf: (range: [DocCaret, DocCaret]) => (page: number) => boolean;
  /** The page caret as paragraph and offset. */
  caretPosition: () => { paragraph: number | null; offset: number | null } | null;
  /** An action works at another place than the caret's now: the readout waits. */
  away?: () => boolean;
  /** Changes when the caret or the selection moves. */
  placeKey: () => unknown;
  t: (key: WordTextKey, params?: Params) => string;
}

/** A pending format, the version of the pages it was asked for in, what its paragraph said in them (`was`) and
 * what it says with the letters typed under it. */
type Waiting = PendingFormat<DocxFormatChange> & { version: string; was: string; text: string };

export function useWordFormat(o: WordFormatOptions) {
  const format = shallowRef<DocxRunFormat | null>(null);
  const ed = o.editor;
  /** The format the next typed text gets (a caret at a word's edge); null when none. */
  const pending = shallowRef<Waiting | null>(null);
  /** The ones whose format is written: the timer and another edit may both ask for it. */
  const written = new WeakSet<Waiting>();
  /** The one whose format is being written: the file does not have it yet. */
  let landing: Waiting | null = null;
  let commitTimer: ReturnType<typeof setTimeout> | null = null;
  // A locked file shows no tools at all; a busy one shows them disabled.
  const visible = computed(() => ed.editable.value && !ed.locked.value);
  const disabled = computed(() => ed.readOnly.value);

  const textOfPara = (p: number) => (o.layout.value ? (paragraphTexts(o.layout.value).get(p)?.text ?? "") : "");

  /** The selection, or the caret (equal ends), as a range of paragraph offsets. */
  function span(): DocxRange | null {
    const r = o.range();
    let ends: Array<{ paragraph: number; offset: number } | null>;
    if (r) ends = r.map((c) => caretToOffset(o.textOf(c.page), c, o.fragmentsOf(c.page)));
    else {
      const p = o.caretPosition();
      ends = p && p.paragraph !== null && p.offset !== null ? [{ paragraph: p.paragraph, offset: p.offset }, { paragraph: p.paragraph, offset: p.offset }] : [null];
    }
    const [a, b] = ends;
    if (!a || !b) return null;
    return { from: a.paragraph, fromText: textOfPara(a.paragraph), fromOffset: a.offset, to: b.paragraph, toText: textOfPara(b.paragraph), toOffset: b.offset };
  }

  /** Whether the pages mark all of `s`, the selection's `span`; said when they do not. */
  function shown(s: DocxRange): boolean {
    const [l, r] = [o.layout.value, o.range()];
    if (!l || !r || rangeSeen(l, o.pagesOf(r), { paragraph: s.from, offset: s.fromOffset }, { paragraph: s.to, offset: s.toOffset })) return true;
    ed.notify("word_range_not_shown", true);
    return false;
  }

  /** The format of `s` as the file has it; null where none can be read. */
  function readAt(s: DocxRange): Promise<DocxRunFormat> | null {
    const [host, a] = [o.port.host(), rangeAddress(o.layout.value, s)];
    return host && a && host.runFormat(a.range, ...targetArgs(a));
  }
  /** What the readout is of: the paragraphs, in the pages they were read in. */
  let told = "";
  const nameOf = (s: DocxRange) => JSON.stringify([o.port.file.key(), o.layout.value?.fileVersion, s.from, s.fromText, s.to, s.toText]);
  /** Whether the readout is of the paragraph the caret is in now: a click is ahead of it. */
  function current(): boolean {
    const s = span();
    return !!s && told === nameOf(s);
  }

  /** Whether `s` is where `p` waits, or in what was typed under it. */
  function covers(p: Waiting, s: DocxRange): boolean {
    return s.from === s.to && p.key === String(s.from) && s.fromOffset >= p.at && s.toOffset <= p.at + p.len;
  }

  let seq = 0;
  let timer: ReturnType<typeof setTimeout> | null = null;
  async function refresh() {
    if (o.away?.()) return schedule();
    const s = span();
    if (!s || !visible.value) return;
    const [mine, name] = [++seq, nameOf(s)];
    try {
      const f = await readAt(s);
      if (!f || mine !== seq) return;
      const p = [pending.value, landing].find((x) => x && covers(x, s));
      format.value = p ? patched(f, p.change) : f;
      told = name;
    } catch {
      // The bar keeps the last readout.
    }
  }
  function schedule() {
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => void refresh(), READ_DELAY_MS);
  }
  watch(() => [o.port.file.key(), o.layout.value?.fileVersion, o.placeKey()], schedule, { immediate: true });

  const controls = computed<FormatControl[]>(() => {
    const locale = o.port.locale?.();
    const bar = wordControls(format.value, o.t, modKey());
    return locale === undefined ? bar : withShownSizes(bar, numbersOf(locale).decimal);
  });

  /** The range a run format applies to: the selection, the word around a caret or an empty
   * paragraph; null when a caret sits at a word's edge (the format then waits, see `apply`). */
  function runRange(s: DocxRange): DocxRange | null {
    if (s.from !== s.to || s.fromOffset !== s.toOffset || !s.fromText) return s;
    const w = wordAround(s.fromText, s.fromOffset);
    return w ? { ...s, fromOffset: w[0], toOffset: w[1] } : null;
  }

  /** Keeps `action` for the text typed next at the caret `s`. */
  function hold(s: DocxRange, action: DocxFormatChange) {
    pending.value = { ...pendingWith(pending.value, String(s.from), s.fromOffset, action), version: o.layout.value?.fileVersion ?? "", was: s.fromText, text: s.fromText };
    format.value = patched(format.value, action);
  }

  /** The caret moved: a pending format that no text was typed into is dropped. */
  watch(
    () => o.placeKey(),
    () => {
      const p = pending.value;
      if (!p || p.len > 0) return;
      const pos = o.caretPosition();
      if (o.range() || !pos || pos.paragraph === null || pos.offset === null) pending.value = null;
      else if (!pendingAfterMove(p, String(pos.paragraph), pos.offset)) pending.value = null;
    },
  );

  /** `p` after text changed in its paragraph: what was typed under it grew, shrank or got an accent; null: something
   * else changed. */
  function edited(p: Waiting, e: { paragraph: number; at: number; inserted: number; removed: number; text: string }): Waiting | null {
    const end = p.at + p.len;
    if (p.key !== String(e.paragraph) || e.at < p.at || e.at + e.removed > end) return null;
    // Another paragraph may have the number by now: it says something else.
    const [was, now] = [Array.from(p.text), Array.from(e.text)];
    was.splice(e.at, e.removed);
    now.splice(e.at, e.inserted);
    return was.join("") === now.join("") ? { ...p, len: p.len + e.inserted - e.removed, text: e.text } : null;
  }

  function stopTimer() {
    if (commitTimer) clearTimeout(commitTimer);
    commitTimer = null;
  }

  /** Text was typed in paragraph `paragraph` (`useWordTyping.afterEdit`): typing where the format
   * waits extends it, anything else ends it; the format is written once the typing rests. */
  function typed(e: { paragraph: number; at: number; inserted: number; removed: number; text: string }) {
    const p = pending.value;
    if (!p) return;
    const next = edited(p, e);
    pending.value = next;
    stopTimer();
    if (!next) {
      if (p.len > 0) void commit(p);
      return;
    }
    if (!next.len) return;
    commitTimer = setTimeout(() => {
      commitTimer = null;
      if (pending.value?.len) void commit(pending.value);
    }, PENDING_COMMIT_MS);
  }

  /** The letters typed under `p` in the pages shown now, wherever writes since took them; null: they are gone,
   * undefined: it cannot be told. */
  function typedUnder(p: Waiting): DocxRange | null | undefined {
    const l = o.layout.value;
    if (!l || !p.len) return null;
    // Where it began stays before what is typed there: letters taken back and typed again are found behind it.
    const start = ed.follow({ paragraph: Number(p.key), offset: p.at, text: p.was }, p.version, l.fileVersion, l.storyBase, "end");
    if (start && start !== GONE && !start.loose && !start.named) {
      const [text, to] = [textOfPara(start.paragraph), start.offset + p.len];
      const letters = (t: string, from: number) => cpSlice(t, from, from + p.len);
      if (cpLength(text) >= to && letters(text, start.offset) === letters(p.text, p.at))
        return { from: start.paragraph, fromText: text, fromOffset: start.offset, to: start.paragraph, toText: text, toOffset: to };
    }
    const told = (offset: number, side: Side) => ed.follow({ paragraph: Number(p.key), offset, text: p.text }, p.version, l.fileVersion, l.storyBase, side);
    let [a, b] = [told(p.at, { end: { paragraph: Number(p.key), offset: p.at + p.len } }), told(p.at + p.len, "end")];
    if (a === GONE || b === GONE) return null;
    if (!a || !b || a.loose || b.loose || a.named || b.named) {
      // Someone else wrote: only where the paragraph still says it.
      if (textOfPara(Number(p.key)) !== p.text) return undefined;
      a = { paragraph: Number(p.key), offset: p.at };
      b = { ...a, offset: p.at + p.len };
    }
    const [fromText, toText] = [textOfPara(a.paragraph), textOfPara(b.paragraph)];
    const end = a.paragraph === b.paragraph && fromText === p.text ? a.offset + p.len : b.offset;
    if (a.paragraph === b.paragraph && end <= a.offset) return null;
    if (end > cpLength(toText)) return undefined;
    return { from: a.paragraph, fromText, fromOffset: a.offset, to: b.paragraph, toText, toOffset: end };
  }

  /** Formats the text typed under the pending format `p` (as one undo step), once it is written. */
  async function commit(p: Waiting): Promise<void> {
    await o.exclusive(() => writeTyped(p), undefined, false);
  }
  /** The same, in the turn of an action; `keep`: where the caret stays. */
  async function writeTyped(p: Waiting, keep?: DocxRange): Promise<void> {
    // Keys typed while this waited are part of the text.
    const cur = pending.value && pending.value.key === p.key && pending.value.at === p.at ? pending.value : p;
    if (pending.value === cur) {
      stopTimer();
      pending.value = null;
    }
    const range = written.has(cur) ? null : typedUnder(cur);
    written.add(p).add(cur);
    if (range === undefined) ed.notify("canvas_edit_conflict", true);
    if (!range) return;
    landing = cur;
    const res = await ed.writeFormat(range, cur.change, keep).finally(() => (landing = null));
    if (res?.revisionId) ed.push({ kind: "format", range, action: cur.change, revisionId: res.revisionId });
    if (res || !o.moved?.()) return;
    // It is asked for again on the new pages.
    written.delete(p);
    written.delete(cur);
    pending.value ??= cur;
  }

  /** The format that waits for typed text goes to the write chain, behind that text and before an Enter's split: the
   * same undo step, without waiting for the pages. */
  function take(): TakenFormat | null {
    const cur = pending.value;
    if (!cur?.len || written.has(cur)) return null;
    stopTimer();
    pending.value = null;
    written.add(cur);
    const { at, len, change } = cur;
    async function write(paragraph: number, text: string, address?: ParaAddress) {
      const range = { from: paragraph, fromText: text, fromOffset: at, to: paragraph, toText: text, toOffset: at + len };
      landing = cur;
      const res = await ed.writeFormat(range, change, undefined, address, true).finally(() => (landing = null));
      if (res?.revisionId) ed.push({ kind: "format", range, action: change, revisionId: res.revisionId });
      return res;
    }
    return { at, len, change, write };
  }

  /** The format that waits for typed text is written now, in the turn of the key that needs it in the file. */
  const flush = async () => (pending.value?.len ? writeTyped(pending.value) : undefined);

  /** `action` waits at the caret for the text typed next (an Enter took the caret along). */
  function carry(action: DocxFormatChange) {
    const s = span();
    if (s && s.from === s.to && s.fromOffset === s.toOffset) hold(s, action);
  }

  /** Writes `action` on the selection (or caret) as one edit and records its undo step. */
  async function apply(action: DocxFormatChange, run: boolean): Promise<boolean> {
    if (ed.refuses()) return false;
    let ok = false;
    await o.exclusive(async () => {
      let s = span();
      const p = pending.value;
      // Right behind text typed under a format, also inside a word: this is for what is typed next.
      let next = false;
      if (p?.len) {
        const at = s && s.from === s.to && s.fromOffset === s.toOffset ? typedUnder(p) : null;
        next = run && !!at && at.to === s!.from && at.toOffset === s!.fromOffset;
        await writeTyped(p, s ?? undefined);
        s = span();
      }
      if (!s) return ed.notify(o.range() ? "word_edit_refused_unsupported" : "word_edit_refused_caret", true);
      if (!shown(s)) return;
      const range = next ? null : run ? runRange(s) : s;
      if (!range) {
        hold(s, action);
        ok = true;
        return;
      }
      const before = format.value;
      format.value = patched(before, action);
      // The selection (or caret) stays on the same characters once the text rewraps.
      const res = await ed.writeFormat(range, action, s);
      if (!res) {
        format.value = before;
        return;
      }
      if (res.revisionId) ed.push({ kind: "format", range, action, revisionId: res.revisionId, keep: s });
      ok = true;
    }, undefined, true, (typed) => {
      // At a caret with no word around it the format waits for the text typed next.
      const s = span();
      // What was typed over a selection has its caret at the end.
      return !!s && (!run || (!(typed && o.range()) && !!runRange(s)));
    });
    return ok;
  }

  /** The controls picked whose turn has not come, and how often the caret had been put somewhere. */
  const asked: { action: DocxFormatChange; moves: number }[] = [];
  /** The paragraph dialog (indents) is open. */
  const indentOpen = ref(false);

  /** A control of the bar was picked. */
  function run(id: string, value?: string): Promise<boolean> {
    if (id === "spacing" && value === INDENT_DIALOG) {
      indentOpen.value = ed.canEdit.value;
      return Promise.resolve(indentOpen.value);
    }
    // A press before the last one's turn came goes by what that one will do, unless the caret was put elsewhere.
    const moves = ed.aims.moves();
    const now = asked.filter((x) => x.moves === moves).reduce((f, x) => patched(f, x.action), format.value);
    const action = wordAction(id, value, now);
    if (!action) return Promise.resolve(false);
    const mine = { action, moves };
    asked.push(mine);
    return apply(action, RUN_IDS.has(id)).finally(() => void asked.splice(asked.indexOf(mine), 1));
  }

  /** ⌘B / ⌘I / ⌘U on the page; true when handled (the default is then prevented). */
  function handleKey(e: KeyboardEvent): boolean {
    if (!ed.editable.value || e.isComposing) return false;
    const k = officeKey(e);
    if (!k) return false;
    e.preventDefault();
    void run(k);
    return true;
  }

  if (getCurrentInstance())
    onBeforeUnmount(() => {
      if (timer) clearTimeout(timer);
      if (commitTimer) clearTimeout(commitTimer);
    });

  return { format, pending, typed, take, flush, carry, controls, visible, disabled, run, apply, handleKey, refresh, span, shown, readAt, current, asking: () => asked.length > 0, indentOpen };
}
