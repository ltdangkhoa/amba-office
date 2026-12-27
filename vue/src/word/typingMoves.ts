/** The keys that move the caret, each in its turn behind the keys before it (`useWordTyping`), and Tab in a table. */
import type { KeySpot } from "./typedKeys";
import type { Aim } from "./caretAim";
import type { typingAim } from "./typingAim";
import type { typingAway } from "./typingAway";
import type { TypingHeld } from "./typingHeld";
import { stepGrapheme } from "./typingModel";
import type { TypingCore } from "./typingSession";

export interface TypingMovesOptions {
  core: Pick<TypingCore, "ed" | "session" | "touch">;
  held: Pick<TypingHeld, "held" | "missed" | "paused">;
  aiming: Pick<ReturnType<typeof typingAim>, "typed" | "at" | "nav">;
  away: ReturnType<typeof typingAway>;
  enqueue: (job: () => Promise<unknown>) => Promise<unknown>;
  leave: () => Promise<boolean>;
  /** A key before this one was not carried out: this one is not either. */
  halts: () => boolean;
  halt: (keep?: boolean) => void;
  /** Runs an action where it was asked for; its write waits for a busy file. */
  run: (job: () => Promise<unknown>) => Promise<unknown>;
  syncPage: (s: NonNullable<TypingCore["session"]["value"]>) => void;
  /** An Enter or a join is not on the pages yet. */
  between: () => boolean;
  /** Types text; `unless`: asked when its turn comes, true when the key did something else. */
  insert: (text: string, own?: boolean, from?: Aim, unless?: () => Promise<boolean>) => void;
}

export function typingMoves({ core: { ed, session, touch }, held, aiming, away, enqueue, leave, halts, halt, run, syncPage, between, insert }: TypingMovesOptions) {
  /** Times a caret key or an action took the caret elsewhere. */
  let moved = 0;
  /** Caret keys not worked off yet. */
  let walking = 0;

  /** No key goes into a kept text while another writer is at work (`paused`), nor moves the caret, which is not drawn. */
  function queue(job: () => Promise<unknown>): Promise<unknown> {
    if (held.paused()) return Promise.resolve();
    moved++;
    walking++;
    return enqueue(async () => (halts() ? undefined : job())).finally(() => walking--);
  }

  /** Moves the page's caret: at once where the pages only look different by now (a format), else on the new ones. */
  async function move(e: KeyboardEvent) {
    const steady = !session.value && !between() && ed.linesHold();
    if (steady || (await leave())) await aiming.nav(e);
    else if (held.held()) await away.key(e);
  }

  /** ←/→ inside the session's paragraph; at its edges the page caret takes over. */
  function step(e: KeyboardEvent) {
    void queue(async () => {
      const dir = e.key === "ArrowRight" ? 1 : -1;
      // The caret moves: the next key starts a new undo step.
      if (session.value?.burst) session.value.burst.at = -Infinity;
      const s = aiming.typed();
      if (s) {
        if (s.range) {
          Object.assign(s, { caret: dir > 0 ? Math.max(...s.range) : Math.min(...s.range), range: null, before: undefined });
          return touch();
        }
        const next = stepGrapheme(s.text, s.caret, dir);
        if (next !== s.caret) {
          s.caret = next;
          s.before = undefined;
          if (s.owned) syncPage(s);
          return touch();
        }
      }
      await move(e);
    });
  }

  /** Runs `job`, which moves the caret to another cell, once what was typed is written and laid out; out of a text
   * that is not saved, too. */
  async function cell(job: () => Promise<boolean | null>, back: boolean, late: boolean) {
    if (halts()) return;
    const left = await leave();
    if (held.held()) return away.tab(job, back, late);
    if (!left) return halt();
    session.value = null;
    await run(job);
  }

  /** Tab in a table. While caret keys wait, whether it is in one is asked when its turn comes (`inCell`): outside
   * it types a tab, ⇧Tab nothing. `first`: takes the key before that in its turn (true; null: it could not say). */
  function tab(job: () => Promise<boolean | null>, inCell: (paragraph: number) => boolean, back: boolean, first?: () => Promise<boolean | null>): Promise<unknown> {
    if (held.paused()) return Promise.resolve();
    const late = !held.held();
    const now = () => aiming.typed()?.paragraph ?? aiming.at()?.paragraph;
    const isCell = (p?: number) => p !== undefined && inCell(p);
    const [asked, inside] = [walking > 0 || !!first, !walking && isCell(now())];
    moved++;
    if (!asked) return enqueue(() => cell(job, back, late));
    const turn = async () => {
      if (halts()) return false;
      const left = await leave();
      if (first && left) {
        session.value = null;
        let taken: boolean | null = false;
        await run(async () => (taken = await first()));
        if (taken === null) halt(true);
        if (taken !== false) return true;
      } else if (first && !inside) {
        // What the paragraph is cannot be asked: no tab is typed in its place.
        if (held.held()) held.missed();
        else halt(true);
        return true;
      }
      if (!inside && !isCell(now())) return false;
      await cell(job, back, late);
      return true;
    };
    if (back) return enqueue(turn);
    insert("\t", false, undefined, turn);
    return Promise.resolve();
  }

  return {
    step,
    nav: (e: KeyboardEvent) => queue(() => move(e)),
    tab,
    /** Caret keys wait: where the caret is when they are done is not known. */
    walking: () => walking > 0,
    /** An action takes the caret elsewhere. */
    acted: () => void moved++,
    /** Where a key pressed now belongs (`TypedKey.at`). */
    spot: (aim: Aim = ed.aims.now()): KeySpot => ({ aim, moved }),
  };
}
