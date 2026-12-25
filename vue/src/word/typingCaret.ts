/**
 * The caret of the text being typed (`useWordTyping`) and the page's own: whose it is now, and the
 * page's put where the session's stands.
 */
import { offsetToCaret } from "./paraOffset";
import type { TypingHeld } from "./typingHeld";
import type { Session, TypingCore } from "./typingSession";
import { caretOfOffset } from "./useWordEditView";

export function typingCaret(core: Pick<TypingCore, "o" | "ed" | "session" | "caughtUp">, held: Pick<TypingHeld, "lost">) {
  const { o, ed, session } = core;

  /** Whether the caret is the one of `s`: typed there, and not put elsewhere since. */
  const caretOf = (s: Session) => s.owned || s.left === ed.aims.moves();
  const holdsCaret = () => !!session.value && !session.value.held && caretOf(session.value);
  ed.onTypedAway(() => !!session.value && !caretOf(session.value));
  /** Keys pressed now have a place, which may be gone once they are taken. */
  const aimed = () => !!session.value?.owned || holdsCaret() || o.caretPosition()?.paragraph != null;

  /** Puts the page caret where the caret of `s` is; false while its page is not read. A view going away
   * has no `useCaretFollow` any more, which else tells that no write's caret is awaited now. */
  function toPage(s: Session): boolean {
    const c = caretOfOffset(o.layout.value!, s.paragraph, s.caret, o.textOf, o.fragmentsOf);
    if (c && c !== "missing") {
      o.setCaret(c);
      ed.pendingCaret.value = null;
    }
    return !!c;
  }

  /** Puts the page caret at the session's caret once the page shows its text. */
  function syncPage(s: Session) {
    const l = o.layout.value;
    if (!l || !core.caughtUp(s) || held.lost(s)) return;
    const c = caretOfOffset(l, s.paragraph, s.caret, o.textOf, o.fragmentsOf);
    if (c && c !== "missing" && offsetToCaret(o.textOf(c.page), o.fragmentsOf(c.page), s.paragraph, s.caret)) o.setCaret(c);
  }

  return { caretOf, holdsCaret, aimed, toPage, syncPage };
}
