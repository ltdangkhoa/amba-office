/** The keys of the Word page view while typing is on (`useWordTyping`), each to the edit it asks for. */
import type { ShallowRef } from "vue";
import type { DeleteKind } from "./typingModel";
import type { Session } from "./typingSession";
import type { WordTypingOptions } from "./typingOptions";

export interface TypingKeysOptions {
  ed: Pick<WordTypingOptions["editor"], "notify">;
  session: ShallowRef<Session | null>;
  /** No key waits to be worked off, and no write's caret for its pages. */
  idle: () => boolean;
  insert: (text: string) => void;
  remove: (dir: 1 | -1, kind: DeleteKind) => void;
  enter: () => void;
  release: () => void;
  undo: () => void;
  redo: () => void;
  /** Left and right inside the paragraph. */
  step: (e: KeyboardEvent) => void;
  /** Any other caret key: the page caret takes over. */
  nav: (e: KeyboardEvent) => void;
}

export const isCaretKey = (e: KeyboardEvent) => ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End", "PageUp", "PageDown"].includes(e.key);

/** Handles a key; true when it was taken. */
export function typingKeys(o: TypingKeysOptions) {
  return function onKey(e: KeyboardEvent): boolean {
    if (e.isComposing || e.keyCode === 229) return false;
    const mod = e.metaKey || e.ctrlKey;
    const k = e.key.toLowerCase();
    if (mod && !e.altKey && (k === "z" || k === "y")) {
      if (e.shiftKey || k === "y") o.redo();
      else o.undo();
      return true;
    }
    if (e.key === "Backspace" || e.key === "Delete") {
      if (e.metaKey) return false;
      o.remove(e.key === "Backspace" ? -1 : 1, e.altKey || e.ctrlKey ? "word" : "char");
      return true;
    }
    if (e.key === "Enter" && !mod && !e.altKey) {
      if (e.shiftKey) o.ed.notify("word_edit_refused_text", true);
      else o.enter();
      return true;
    }
    // Ctrl/⌥ Tab types a real tab even in a table cell, where plain Tab goes to the next cell.
    if (e.key === "Tab" && !e.metaKey && !e.shiftKey) {
      o.insert("\t");
      return true;
    }
    if (e.key === "Escape" && o.session.value?.owned) {
      o.release();
      return true;
    }
    if (!isCaretKey(e) || ((!o.session.value || (o.session.value.held && !o.session.value.owned)) && o.idle())) return false;
    if ((e.key === "ArrowLeft" || e.key === "ArrowRight") && !mod && !e.altKey && !e.shiftKey) o.step(e);
    else o.nav(e);
    return true;
  };
}
