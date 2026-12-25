/**
 * The end of typing in the Word page view: the view is closed, shows another file or goes with
 * its window. Everything typed is still written, in order, by the same queue and write chain
 * (`useWordTyping`); what the file refuses then is kept by the host (`WordClosing.lastWrites`).
 */
import type { ShallowRef } from "vue";
import type { WordClosing, WordOwedText } from "./port";
import { typedText, type TypedKey } from "./typedKeys";
import type { Session } from "./typingSession";

export interface TypingCloseOptions {
  closing: Pick<WordClosing, "lastWrites">;
  /** Its text was dropped with a refused split or join, and the reason shown. */
  dead: (s: Session) => boolean;
  session: ShallowRef<Session | null>;
  composition: ShallowRef<string>;
  /** A key, a pause or a write is still to be worked off. */
  busy: () => boolean;
  /** Works off one round of the input queue and the write chain; true when nothing followed. */
  round: () => Promise<boolean>;
  insert: (text: string) => void;
  /** `text`, not written, with what was typed at other places behind a text that was refused. */
  later: (text?: string) => string;
  /** The view is gone or shows another file: nothing of the bar is owed any more. */
  forget: () => void;
  /** The window's last writes are done and the view is still there, with `text`, keys that no
   * paragraph took. */
  inUse: (text: string) => void;
}

export function typingClose(o: TypingCloseOptions) {
  /** Sessions edited since their last write, and typed text not yet in a session. */
  const unwritten = new Set<Session>();
  const untaken = new Set<TypedKey>();
  let leaving: Promise<void> | null = null;
  /** The view itself goes. One whose window was to close may stay ("Keep open"), and what was not
   * written is still owed then. */
  let gone = false;
  /** The composition was written when the view went away: its end adds nothing. */
  let composed = false;

  const late = () => [...unwritten].filter((s) => s.text !== s.saved);

  /** The text the file does not have, a line per paragraph and per place. */
  function owed(): WordOwedText | null {
    const sessions = late();
    const text = [o.later(sessions.map((s) => s.text).join("\n")), typedText(untaken)].filter(Boolean).join("\n");
    return text ? { place: `para=${sessions[0]?.paragraph ?? o.session.value?.paragraph ?? 0}`, text } : null;
  }

  function clear() {
    unwritten.clear();
    untaken.clear();
  }

  async function drain() {
    while (!(await o.round()));
  }

  /** The view goes away (`window`: with its window): everything typed is written, a composition
   * as it stands. Null when nothing is owed. */
  function finish(window = false): Promise<void> | null {
    gone = !window || (gone && !!leaving);
    if (leaving) return leaving;
    const typed = o.composition.value;
    for (const s of late()) if (o.dead(s)) unwritten.delete(s);
    if (!typed && !o.busy() && !untaken.size && !late().length && !o.later()) return null;
    // `run` starts a tick later: the composition is in the queue by then.
    leaving = o.closing.lastWrites({ run: () => Promise.resolve().then(drain), owed }, window).then(() => {
      leaving = null;
      // All of it is written or offered. What stayed here would be owed again, without end.
      if (gone) return (o.forget(), clear());
      const text = typedText(untaken);
      untaken.clear();
      o.inUse(text);
    });
    if (typed) {
      o.composition.value = "";
      composed = true;
      o.insert(typed);
    }
    return leaving;
  }

  return {
    unwritten,
    untaken,
    clear,
    finish,
    /** The last writes still running; null while the view is in use. */
    leaving: () => leaving,
    composing: () => void (composed = false),
    composed: () => composed,
  };
}
