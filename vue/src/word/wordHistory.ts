/**
 * The undo and redo stacks of the Word page view. Every ⌘Z and ⌘⇧Z is honoured, in
 * the order pressed: each waits for the write before it (a key's save, a format bar action,
 * the previous undo) instead of being dropped while the file is being written.
 *
 * A step pushed `onto` the step on top joins it as one undo step (Word undoes "select, type"
 * at once): undo takes the group's steps back last first, redo writes them again first first.
 * When the file refuses one of them partway, the steps that went through move to the other
 * stack and the rest stay, so the next ⌘Z or ⌘⇧Z never writes a step twice.
 *
 * A step says where it goes by number. Those numbers hold as long as only our own writes lie between
 * its last write and now; after somebody else's version it is asked first (`foreign`, `stepsHold`). A
 * step refused stays on its stack, and nothing is written.
 */
import { ref, toRaw, type Ref } from "vue";
import type { DocxPageLayout } from "./types";
import { storyKey } from "./storyTarget";
import { paragraphTexts } from "./wordDoc";
import type { WordEditStep } from "./wordEditStep";

export type Grouped<S> = S | { kind: "group"; steps: S[] };

export interface WordHistoryOptions<S> {
  /** Writes one side of `step`; true when it went through. `more`: further steps of the same
   * group follow (the pages need not be laid out in between). */
  apply: (step: S, forward: boolean, more: boolean) => Promise<boolean>;
  /** Resolves once no write of the file is on its way. */
  settled: () => Promise<void>;
  /** The file takes no writes (locked): the key does nothing. A busy one is waited for by the write. */
  blocked: () => boolean;
  /** A step was undone (`forward` false) or redone. */
  done: (forward: boolean) => void;
  /** What the next write goes on from: the same answer as earlier when only our own writes were made since. */
  line: () => unknown;
  /** Somebody else wrote since `steps` (in the order they are to be written) were last written: whether
   * they may be all the same. Says why when not. */
  foreign: (steps: S[], forward: boolean) => boolean;
  limit: number;
}

const stepsOf = <S>(e: Grouped<S>): S[] => (isGroup(e) ? e.steps : [e]);
const entryOf = <S>(steps: S[]): Grouped<S> => (steps.length === 1 ? steps[0] : { kind: "group", steps });
function isGroup<S>(e: Grouped<S>): e is { kind: "group"; steps: S[] } {
  return (e as { kind?: unknown }).kind === "group" && Array.isArray((e as { steps?: unknown }).steps);
}

/** The paragraphs a step finds from `step.paragraph` on, and those it leaves there. Null: the step goes by
 * more than their texts, or takes out paragraphs whose texts it does not know. */
function sides(step: WordEditStep, forward: boolean): [string[], string[]] | null {
  let was: string[];
  let now: string[];
  if (step.kind === "text") [was, now] = [[step.before], [step.after]];
  else if (step.kind === "split") [was, now] = [[step.before ?? step.first + step.second], [step.first, step.second]];
  else if (step.kind === "merge") [was, now] = [[step.first, step.second], [step.first + step.second]];
  else if (step.kind === "break") [was, now] = [step.dropped ? [step.text, step.after] : [step.text], [step.after]];
  else if (step.kind === "range") {
    const { from, to, fromText, toText } = step.range;
    // What stands between the ends was not kept: it may be somebody else's by now.
    if (forward && to > from + 1) return null;
    was = from === to ? [fromText] : [fromText, ...Array<string>(to - from - 1).fill(""), toText];
    now = [step.merged];
  } else return null;
  return forward ? [was, now] : [now, was];
}

/** Whether `steps`, written one after the other, find in `l` the very paragraphs they were made on, though
 * somebody else wrote since: each text they expect stands at its number, is not empty and is the only one like
 * it in its story, or an earlier one of these steps put it there. Any other step holds only when undone, and alone:
 * the file itself then compares all it wrote. `l` null: the pages do not show the file as it is. */
export function stepsHold(l: DocxPageLayout | null, steps: WordEditStep[], forward: boolean): boolean {
  const places = steps.flatMap((s) => (s.kind === "range" ? [s.range.from] : "paragraph" in s && sides(s, false) ? [s.paragraph] : []));
  if (!places.length) return !forward;
  if (!l || l.partial || l.truncated || places.length < steps.length) return false;
  const key = storyKey(l, places[0]);
  const base = l.storyBase ?? 0;
  const ids = key ? (l.stories ?? []).map((_, i) => base + i).filter((p) => storyKey(l, p) === key) : Array.from({ length: l.paragraphCount }, (_, p) => p);
  const texts = paragraphTexts(l);
  // The whole file is laid out here: a paragraph without a text has no place on the pages (a cell a merge
  // covers, a positioned table), so nobody types in it. It keeps its number, and no step finds it.
  const story = ids.map((p) => ({ text: texts.get(p)?.text, ours: false }));
  return steps.every((step, n) => {
    const both = sides(step, forward);
    const at = places[n] - ids[0];
    if (!both || at < 0) return false;
    const [finds, leaves] = both;
    const only = (text: string) => !!text && story.filter((p) => p.text === text).length === 1;
    if (!finds.every((text, i) => story[at + i]?.text === text && (story[at + i].ours || only(text)))) return false;
    story.splice(at, finds.length, ...leaves.map((text) => ({ text, ours: true })));
    return true;
  });
}

export function wordHistory<S extends object>(o: WordHistoryOptions<S>) {
  const undoStack = ref([]) as Ref<Grouped<S>[]>;
  const redoStack = ref([]) as Ref<Grouped<S>[]>;
  let line: Promise<void> = Promise.resolve();
  /** What each step's last write, undo or redo left the file at. */
  const left = new WeakMap<object, unknown>();
  const wrote = (step: S) => left.set(toRaw(step), o.line());

  /** Records a new step (the redo steps are dropped); with `onto` still on top, it joins it. */
  function push(step: S, onto?: S) {
    wrote(step);
    const top = undoStack.value[undoStack.value.length - 1];
    const last = top === undefined ? undefined : stepsOf(top)[stepsOf(top).length - 1];
    // The stacks hold reactive copies: compare the steps themselves.
    if (onto !== undefined && last !== undefined && toRaw(last) === toRaw(onto)) {
      undoStack.value[undoStack.value.length - 1] = entryOf([...stepsOf(top), step]);
    } else {
      undoStack.value.push(step);
      if (undoStack.value.length > o.limit) undoStack.value.shift();
    }
    redoStack.value = [];
  }

  async function replay(forward: boolean) {
    await o.settled();
    if (o.blocked()) return;
    const [from, to] = forward ? [redoStack, undoStack] : [undoStack, redoStack];
    const entry = from.value[from.value.length - 1];
    if (!entry) return;
    const steps = stepsOf(entry);
    const order = forward ? steps : [...steps].reverse();
    const now = o.line();
    if (order.some((s) => left.get(toRaw(s)) !== now) && !o.foreign(order, forward)) return;
    let n = 0;
    while (n < order.length && (await o.apply(order[n], forward, n < order.length - 1))) wrote(order[n++]);
    // A conflict drops the history while the step was written: nothing is left to move.
    if (!n || from.value[from.value.length - 1] !== entry) return;
    from.value.pop();
    const moved = order.slice(0, n);
    const rest = order.slice(n);
    if (rest.length) from.value.push(entryOf(forward ? rest : rest.reverse()));
    to.value.push(entryOf(forward ? moved : moved.reverse()));
    o.done(forward);
  }

  /** Runs after every key before it; resolves once this one is done. */
  function queued(forward: boolean): Promise<void> {
    const job = line.then(() => replay(forward));
    line = job.catch(() => undefined);
    return job;
  }

  function clear() {
    undoStack.value = [];
    redoStack.value = [];
  }

  return { undoStack, redoStack, push, undo: () => queued(false), redo: () => queued(true), clear };
}
