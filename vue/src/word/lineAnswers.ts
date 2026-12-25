/**
 * What the text lines of the pages do not tell is asked of the layout (`docx_hit`, `docx_step`): the
 * place under a point in text whose places are not known, a step into it, a view height up or down, the
 * document's ends. An answer is of the layout it was asked of: with another one the same is asked anew.
 */
import { ref } from "vue";
import type { WordAnswer, WordHost, WordStep } from "./port";
import type { DocxPageLayout } from "./types";

export type PointAsked = Parameters<NonNullable<WordHost["hit"]>>[1];

export interface LineAnswersOptions {
  host: () => Pick<WordHost, "hit" | "step"> | null;
  layout: () => DocxPageLayout | null;
  isStale: (e: unknown) => boolean;
  /** Lays the pages out again: the ones shown are not the current ones. */
  reload: () => unknown;
}

export type LineAnswers = ReturnType<typeof lineAnswers>;

/** Questions and answers kept for one layout. */
const KEPT = 500;

export function lineAnswers(o: LineAnswersOptions) {
  /** Counts the answers, for what waits for one. */
  const count = ref(0);
  let of: string | null = null;
  let told = new Map<string, WordAnswer | null>();
  let asked = new Set<string>();

  function current(): DocxPageLayout | null {
    const l = o.layout();
    const seen = l?.seen ?? null;
    if (seen !== of) [of, told, asked] = [seen, new Map(), new Set()];
    return seen === null ? null : l;
  }

  function ask(question: object, send: (host: NonNullable<ReturnType<typeof o.host>>, l: DocxPageLayout) => Promise<WordAnswer | null> | undefined): WordAnswer | null | undefined {
    const l = current();
    if (!l) return undefined;
    const key = JSON.stringify(question);
    if (told.has(key)) return told.get(key);
    if (asked.has(key)) return undefined;
    const host = o.host();
    const job = host && send(host, l);
    if (!job) return null;
    if (told.size > KEPT) told.clear();
    const mine = asked;
    mine.add(key);
    const answer = (a: WordAnswer | null) => {
      if (mine !== asked) return;
      mine.delete(key);
      told.set(key, a);
      count.value++;
    };
    // Not of this layout any more: the question stays open until the new one is there.
    const old = () => mine === asked && void o.reload();
    job.then(
      (a) => (a && a.generation !== l.generation ? old() : answer(a)),
      (e) => (o.isStale(e) ? old() : answer(null)),
    );
    return undefined;
  }

  return {
    count,
    /** An answer is on its way. */
    pending: () => !!current() && asked.size > 0,
    /** The place under a point; null: there is none, undefined: the answer is on its way. */
    hit: (at: PointAsked) => ask(at, (host, l) => host.hit?.(l.seen!, at, !!l.markup)),
    /** Where a step leads; as for `hit`. */
    step: (step: WordStep) => ask(step, (host, l) => host.step?.(l.seen!, step, !!l.markup)),
  };
}
