/**
 * Typing bursts of the Word page view: Word undoes a burst of typing at once, Enter
 * included, until the caret moves away, another action (format, table, paste) runs or the
 * user pauses. A burst rides on the typing session (an Enter's new paragraph takes it over), so
 * a click or arrow key, which starts or moves the session, ends it; its writes (text, splits)
 * are pushed `onto` the burst's last step and join it as one undo step. Any other step pushed
 * in between ends the join by itself (`wordHistory.push` joins only onto the step on top).
 *
 * Its text writes carry its `id`: the host records one revision for the burst's
 * first write and moves it to each later write of the same burst while the file is exactly what
 * the previous one made (`typing_burst.rs`); such a write extends the burst's text step
 * (`extendsStep`) instead of adding one, so the step's revision undoes the whole burst.
 */
import type { WordEditStep } from "./wordEditStep";

/** A pause between two keys longer than this starts a new undo step, ms. The typed text is
 * written after a shorter pause (`SAVE_IDLE_MS`), so a burst may be written in several
 * writes (Enters included); they join one undo step. */
export const BURST_PAUSE_MS = 400;

export interface Burst {
  /** Sent with its text writes: the host's one revision per burst. */
  id: string;
  /** When its last key was pressed (`Date.now()`). */
  at: number;
  /** Its last step written to the file. */
  last?: WordEditStep;
}

/** The burst a key pressed `at` belongs to: `cur` while the pause since its last key is short,
 * else a new one. */
export function burstFor(cur: Burst | undefined, at: number, pauseMs = BURST_PAUSE_MS): Burst {
  if (cur && at - cur.at <= pauseMs) {
    cur.at = at;
    return cur;
  }
  return { id: nextId(), at };
}

/** Ids unique to this window, so two windows on one file never share a burst. */
const windowId = Math.random().toString(36).slice(2, 10);
let seq = 0;
const nextId = () => `${windowId}-${++seq}`;

/** A burst no key can join (a paste is one undo step of its own). */
export const sealedBurst = (): Burst => ({ id: nextId(), at: -Infinity });

/** Records `step` as the burst's last write; returns the step it joins (undefined: a new step). */
export function joinBurst(b: Burst | undefined, step: WordEditStep): WordEditStep | undefined {
  if (!b) return undefined;
  const onto = b.last;
  b.last = step;
  return onto;
}

/** Whether `step`'s write was saved but is missing from the file's history: the burst's last
 * text write had a revision and this one has none (no room for its copy). A file without a
 * history never had one. Ask before the step joins the burst: then it is true once a burst. */
export function lostHistory(b: Burst | undefined, step: WordEditStep): boolean {
  return step.kind === "text" && !step.revision && b?.last?.kind === "text" && !!b.last.revision;
}

/** When the host recorded `step`'s write in the revision of the burst's last step (same
 * paragraph, same revision: a later write of the burst), that step now ends at `step`'s
 * text and is returned; `step` is not a new one. */
export function extendsStep(b: Burst | undefined, step: WordEditStep): WordEditStep | undefined {
  const last = b?.last;
  if (step.kind !== "text" || last?.kind !== "text" || !step.revision || last.revision !== step.revision || last.paragraph !== step.paragraph) return undefined;
  last.after = step.after;
  return last;
}
