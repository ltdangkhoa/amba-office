/** ⌘Z and ⌘⇧Z behind typed text (`useWordTyping`). */
import type { TypingHeld } from "./typingHeld";
import type { TypingCore } from "./typingSession";

export interface TypingUndoOptions extends Pick<TypingCore, "ed" | "session"> {
  held: Pick<TypingHeld, "inTheWay" | "waits" | "takeBack">;
  enqueue: (job: () => Promise<unknown>) => Promise<unknown>;
  leave: () => Promise<boolean>;
  /** A key before this one was not carried out: this one is not either (told once). */
  stopped: () => boolean;
  /** An action took the caret elsewhere. */
  acted: () => void;
  /** The keys behind this one are carried out again. */
  goOn: () => void;
  /** No key, pause or write is still to be worked off. */
  quiet: () => boolean;
  /** The writes asked for so far. */
  saves: () => Promise<unknown>;
}

export function typingUndo({ ed, session, held, enqueue, leave, stopped, acted, goOn, quiet, saves }: TypingUndoOptions) {
  /** What was typed is written first. */
  function replay(step: () => Promise<unknown>) {
    if (held.inTheWay(true)) return;
    if (ed.fileBusy.busy.value) return ed.notify("canvas_edit_busy_notice", true);
    acted();
    void enqueue(async () => {
      if (stopped()) return;
      await leave();
      if (held.inTheWay()) return;
      session.value = null;
      await step();
    });
  }

  /** While text waits for the file, ⌘Z takes that back and nothing the file has. */
  function undo() {
    if (!held.waits() || quiet()) return replay(ed.undo);
    const top = () => ed.undoStack.value[ed.undoStack.value.length - 1];
    const [last, sent] = [top(), saves()];
    held.takeBack();
    void enqueue(async () => {
      // A key the queue was at by then, and a write that was under way.
      if (session.value) held.takeBack(true);
      goOn();
      await sent;
      if (top() !== last) await ed.undo();
    });
  }

  return { undo, redo: () => replay(ed.redo) };
}
