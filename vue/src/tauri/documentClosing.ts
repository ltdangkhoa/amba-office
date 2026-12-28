/**
 * The last writes of a text document or a deck, in the one way to close a file
 * (`onFinish` in `office`, as `useTyping.finish` of the sheet editor): what is typed is written
 * first, and the file stays open with what could not be.
 */
import type { WordClosing as DocumentClosing, WordOwedText as OwedText } from "../word/port";
import { delayedFlag } from "../sheet/delayedFlag";
import { onBeforeUnmount, ref, watch } from "vue";
import { noteFailure, noteWritten } from "./elsewhere";
import type { Office } from "./office";
import type { Closing, Dropped } from "./openFile";
import { sayRepaired } from "./repaired";

type Typing = Parameters<DocumentClosing["typedBy"]>[0];

/** While the window closes: how long the editor may go on without writing (ms). Less than the app waits for a page that says nothing. */
const QUIET_WAIT = 2000;
/** What is typed during the last writes is written too, this many times. */
const ROUNDS = 5;

const later = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

export interface DocumentClosingOptions {
  /** The editor keeps every text the file refused, and shows it. One that lets some go is asked twice: what it does not owe again is shown in the notice. */
  keepsRefused: boolean;
  /** Whether the editor shows a text that the file refused: until it is written or dropped, not all is saved. */
  kept?: () => boolean;
  /** The text of a comment that is typed but not sent (`onFinish`). */
  waits?: () => string | null;
}

/** Call it in the setup of the pane around the editor. The port's writes go through `watchWrites`. */
export function useDocumentClosing(office: Office, { keepsRefused, kept = () => false, waits }: DocumentClosingOptions) {
  const { file, say } = office;
  let typing: Typing | null = null;
  const flushes: (() => Promise<unknown> | null)[] = [];
  /** What the file does not have after the last writes; null while nobody asked for them. */
  let left: OwedText[] | null = null;
  const running = ref(0);
  /** Failed writes so far, for `finish`. */
  let failures = 0;

  /** `writes` with every call counted. */
  function watchWrites<T extends object>(writes: T): T {
    const counted =
      (write: (...args: unknown[]) => Promise<unknown>) =>
      async (...args: unknown[]) => {
        running.value++;
        try {
          const call = write(...args);
          office.writing(call);
          const done = await call;
          // Another text may still wait.
          file.unsaved = kept();
          noteWritten(office, done);
          if (file.format === "doc" || file.format === "ppt") void sayRepaired(office);
          return done;
        } catch (e) {
          // "noChange": the file has it already.
          if ((e as { reason?: string } | null)?.reason !== "noChange") {
            failures++;
            file.unsaved = true;
          }
          noteFailure(file, e);
          throw e;
        } finally {
          running.value--;
        }
      };
    return Object.fromEntries(Object.entries(writes).map(([name, write]) => [name, counted(write)])) as T;
  }

  watch(kept, (on) => (file.unsaved = on));

  /** Waits until `done`. False when the window is closing and the editor does something else than writing for long. */
  async function until(done: () => boolean, closing?: Closing, writes?: Promise<unknown>): Promise<boolean> {
    while (!done()) {
      await Promise.race([writes, later(50)].filter((p) => p !== undefined));
      if (!closing) continue;
      if (running.value) closing.since = performance.now();
      else if (!done() && performance.now() - closing.since > QUIET_WAIT) return false;
    }
    return true;
  }

  /** Asks the editor for its last writes; null when it has none, else whether they ended. */
  async function flush(closing?: Closing): Promise<boolean | null> {
    left = [];
    const writes = flushes.map((start) => start()).filter((w) => w !== null);
    if (!writes.length) return null;
    let ended = false;
    const all = Promise.allSettled(writes).then(() => (ended = true));
    return until(() => ended, closing, all);
  }

  async function lastWritten(closing?: Closing): Promise<boolean | Dropped> {
    const before = failures;
    for (let round = 0; round < ROUNDS; round++) {
      const done = await flush(closing);
      if (done === false) return false;
      // Also a write that is no text, such as a format.
      if (!(await until(() => !running.value, closing))) return false;
      const owed = left ?? [];
      if (failures === before && !owed.length) {
        if (done === null) return true;
        continue;
      }
      if (keepsRefused) return false;
      if ((await flush(closing)) === false) return false;
      const again = left ?? [];
      const text = owed.filter((o) => o.text && !again.some((l) => l.text === o.text)).map((o) => o.text);
      return text.length ? { text: text.join("\n") } : false;
    }
    return false;
  }

  async function finish(closing?: Closing): Promise<boolean | Dropped> {
    try {
      return await lastWritten(closing);
    } finally {
      left = null;
    }
  }
  onBeforeUnmount(office.onFinish(finish, waits));

  const saving = delayedFlag();
  watch(running, (now, before) => (now && !before ? saving.begin() : now || saving.end()));
  watch(saving.shown, (on) => (file.saving = on));

  const lastWrites: DocumentClosing["lastWrites"] = async (job, window) => {
    await job.run().catch((e: unknown) => console.error("The last writes failed:", e));
    const owed = job.owed();
    if (!owed) return;
    // `finish` asks as a window does, for then the editor keeps what it can in its place.
    if (window && left) return void left.push(owed);
    // `finish` has given up waiting, or the pane is gone.
    if (owed.text && !(window && keepsRefused)) say("text_dropped", { value: owed.text, place: file.name }, true);
  };

  const closing: DocumentClosing = {
    // A file gets its editor once, and another id when it is opened again.
    held: () => null,
    isOther: () => false,
    lastWrites(job, window) {
      const done = lastWrites(job, window);
      // Between two of them no write is on its way.
      office.writing(done);
      return done;
    },
    onWindowClose: (flush) => void flushes.push(flush),
    typedBy: (t) => void (typing = t),
    leaving: () => typing?.leaving() ?? null,
    // Nothing is kept from an earlier view: a file with such a text does not close.
    offerKept: () => {},
  };

  return { closing, watchWrites };
}
