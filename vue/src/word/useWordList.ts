/**
 * Lists in the Word page view: Tab and Shift+Tab move a list item one level in or out
 * (`docx_list`, levels 0–8; outside a list Tab keeps typing a tab), Enter on an empty list item
 * ends the list, and Backspace at the start of a list item removes its marker before it joins
 * the paragraph above. The bullet and numbering buttons are the format bar's (`useWordFormat`).
 *
 * Each action is one write run in the typing queue (`typing.exclusive`, or from inside
 * it for Enter and Backspace: `useWordTyping` asks `key` once what was typed is written), one
 * undo step each: undo restores the revision snapshot, redo runs the action again.
 */
import { IDLE_WAIT_MS } from "amba-office-render";
import type { WordPort } from "./port";
import type { DocxListAction, DocxRange, DocxRunFormat } from "./types";
import { errorOf } from "./editErrors";
import type { useWordEditor } from "./useWordEditor";
import type { useWordFormat } from "./useWordFormat";

/** The deepest list level (Word's nine levels). */
export const MAX_LIST_LEVEL = 8;

/** Sends a write, again once a busy file is free; null when it was not carried out (`TypingHeld.tried`). */
export type Tried = <T>(call: () => Promise<T | null>) => Promise<T | null>;

/** Whether a paragraph is a list item; "ask": only `key` can tell, in the paragraph's own place; null: the file did
 * not tell in time, which is said. */
export type InList = boolean | "ask" | null;

/** Longest wait for the format of a paragraph a key was pressed in, ms (a busy file is waited for as by a write); how often a busy file is asked again meanwhile. */
const READ_MS = 3000;
const AGAIN_MS = 100;

export interface WordListOptions {
  editor: ReturnType<typeof useWordEditor>;
  /** Runs a write once typing is written (`useWordTyping.exclusive`). */
  exclusive: (job: () => Promise<unknown>) => Promise<unknown>;
  fmt: ReturnType<typeof useWordFormat>;
  port: Pick<WordPort, "host">;
  /** The caret's offset in a typing session not yet on the page (null without one). */
  typedCaret?: () => number | null;
  /** Caret keys wait: where the caret is when they are done is not known. */
  walking?: () => boolean;
  /** Tab whose paragraph is not told yet, in its turn: `first` takes it as a list's (true; null: it was
   * not told), or it is what it is outside a list. */
  tab: (back: boolean, first: () => Promise<boolean | null>) => Promise<unknown>;
}

const once: Tried = (call) => call();

export function useWordList(o: WordListOptions) {
  const ed = o.editor;

  /** Writes `action` on `range` and records its undo step; false when it was refused. */
  async function write(range: DocxRange, action: DocxListAction, tried: Tried = once): Promise<boolean> {
    const res = await tried(() => ed.writeList(range, action));
    if (!res) return false;
    if (res.revisionId) ed.push({ kind: "list", range, action, revisionId: res.revisionId });
    return true;
  }

  let waiting = 0; // levels asked for whose turn has not come
  /** Moves the selection's (or the caret's) list paragraphs one level in or out. */
  async function level(action: "indent" | "outdent"): Promise<boolean> {
    if (ed.refuses()) return false;
    let ok = false;
    waiting++;
    await o.exclusive(async () => {
      const range = o.fmt.span();
      if (range && o.fmt.shown(range)) ok = await write(range, action);
    }).finally(() => waiting--);
    return ok;
  }

  /** Tab / Shift+Tab inside a list; true when handled (the default is then prevented). */
  function handleKey(e: KeyboardEvent): boolean {
    if (!ed.editable.value || e.isComposing || e.key !== "Tab" || e.metaKey || e.ctrlKey || e.altKey) return false;
    const f = o.fmt.format.value;
    // An action before it that waits may make it an item, or move it.
    const told = !waiting && !o.fmt.asking?.() && o.fmt.current();
    if (told && (!f || !isItem(f))) return false;
    // As in Word, Tab moves the level only at an item's start or over several paragraphs;
    // elsewhere in the item it types a tab.
    const at0 = o.fmt.span();
    const typed = o.typedCaret?.() ?? null;
    // No caret: Tab is what it is anywhere else.
    if (!at0 && typed === null && !o.walking?.()) return false;
    if (!e.shiftKey && (typed !== null ? typed > 0 : !!at0 && at0.from === at0.to && (at0.fromOffset > 0 || at0.toOffset > 0))) return false;
    e.preventDefault();
    const deeper = !e.shiftKey;
    if (!told) void o.tab(e.shiftKey, () => tabHere(deeper));
    else if (moves(f!, deeper)) void level(deeper ? "indent" : "outdent");
    return true;
  }
  /** A list's first and last levels are the ends: nothing to move. */
  const moves = ({ listLevel: at }: DocxRunFormat, deeper: boolean) => at === null || (deeper ? at < MAX_LIST_LEVEL : at > 0);
  const isItem = (f: DocxRunFormat | "none"): f is DocxRunFormat => f !== "none" && (f.list === "bullet" || f.list === "number");

  /** Says why a key is not carried out. */
  const refused = (why: "canvas_edit_busy_notice" | "canvas_edit_conflict" | "word_held_failed" | "word_edit_refused_caret") => (ed.notify(why, true), null);

  /** The format of `range`, asked for now, of a busy file until it answers; "none" where the file never tells one (a
   * paragraph in a tracked insertion or a content control), "failed" when it could not be read, null when it does
   * not answer in time (said). */
  async function ask(range: DocxRange): Promise<DocxRunFormat | "none" | "failed" | null> {
    let [over, busy] = [false, false];
    async function read(): Promise<DocxRunFormat | "none" | "failed" | null> {
      while (!over) {
        try {
          return (await o.fmt.readAt(range)) ?? "failed";
        } catch (e) {
          const why = errorOf(e);
          if (why.kind === "refused" && why.reason !== "notFound") return "none";
          if (!(busy = why.kind === "busy")) return "failed";
        }
        await new Promise((r) => setTimeout(r, AGAIN_MS));
      }
      return null;
    }
    let timer: ReturnType<typeof setTimeout> | undefined;
    const late = new Promise<null>((r) => {
      const end = () => r(null);
      timer = setTimeout(() => (busy || ed.fileBusy.busy.value ? (timer = setTimeout(end, IDLE_WAIT_MS - READ_MS)) : end()), READ_MS);
    });
    const f = await Promise.race([read(), late]);
    over = true;
    clearTimeout(timer);
    return f ?? refused(busy || ed.fileBusy.busy.value ? "canvas_edit_busy_notice" : "word_held_failed");
  }

  /** Tab in its turn, its paragraph's format asked for: false outside a list, null when it was not told or cannot be done now. */
  async function tabHere(deeper: boolean, turn = 0): Promise<boolean | null> {
    const range = o.fmt.span();
    const f = range && (await ask(range));
    if (!range) return refused("word_edit_refused_caret");
    if (f === "failed") return refused("word_held_failed");
    if (!f) return null;
    if (!isItem(f)) return false;
    if (ed.refuses()) return null;
    if (!o.fmt.shown(range)) {
      // Someone else's pages came while the file was asked: the caret went along to its paragraph, if that is there still.
      const now = o.fmt.span();
      return turn < 3 && now && now.fromText === range.fromText && now.toText === range.toText ? tabHere(deeper, turn + 1) : refused("canvas_edit_conflict");
    }
    if (!moves(f, deeper)) return true;
    return (await write(range, deeper ? "indent" : "outdent")) || ed.refusal()?.kind !== "busy" ? true : null;
  }

  /**
   * Enter on an empty item or Backspace at an item's start, asked from inside the typing queue
   * once the text is written and the caret is on the page: takes the paragraph out of its list
   * and returns true; false when the paragraph is not in a list (the key goes on as usual), null when the
   * key could not be carried out (a busy file is waited for: `tried`), or the file did not tell what the paragraph
   * is. `known`: it is an item, which is not asked again.
   */
  async function key(kind: "enter" | "backspace", tried: Tried = once, known = false): Promise<boolean | null> {
    if (ed.locked.value) return null;
    if (!o.port.host()) return false;
    const at = o.fmt.span();
    if (!at) return refused("word_edit_refused_caret");
    if (kind === "enter" && at.fromText !== "") return false;
    const range: DocxRange = { ...at, to: at.from, toText: at.fromText, toOffset: at.fromOffset };
    if (!known) {
      const f = await ask(range);
      if (f === "failed") return refused("word_held_failed");
      if (!f) return null;
      if (!isItem(f)) return false;
    }
    if (await write(range, "clear", tried)) return true;
    const why = ed.refusal();
    // It is none by now: the file finds nothing to change.
    return why?.kind === "refused" && why.reason === "noChange" ? false : null;
  }

  /** Whether paragraph `p` of the pages, in which a key was pressed, is a list item: the bar's readout of it (cheap,
   * nothing is asked), asked for when the bar still reads another one. `sure`: the file has it at that number, wherever the
   * page's caret is. */
  function inList(p: number, sure = false): InList | Promise<InList> {
    const at = o.fmt.span();
    const here = at?.from === p;
    if (here && o.fmt.current()) return !!o.fmt.format.value && isItem(o.fmt.format.value);
    if (!here && !sure) return "ask";
    return ask(here ? at : { from: p, fromText: "", fromOffset: 0, to: p, toText: "", toOffset: 0 }).then((f) => (f === "failed" ? "ask" : f && isItem(f)));
  }

  return { handleKey, key, level, inList };
}
