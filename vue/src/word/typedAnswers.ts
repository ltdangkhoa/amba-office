/**
 * Asks the layout for the lines of the typed text and keeps the last answer. One question is on its way at a
 * time: what is typed meanwhile goes into the next one, with the newest text. Without an answer (the text is
 * refused, a read failed, a host that lays out no typed text) the text stays as it was drawn until the pages
 * of the written file are there.
 */
import { shallowRef } from "vue";
import type { WordHost } from "./port";
import { decodeTypedLines, type TypedLines } from "./textLines";
import type { TypedQuestion } from "./typedAsk";
import { rowsOfAnswer, type TypedRows } from "./typedRows";

/** What an answer has to be known by, to tell whether it is still about what is drawn. */
export interface AskedAbout {
  /** The session the typing began in, and the line of versions of the file (`FileLine`). */
  root: object;
  line: object;
  /** The number its first paragraph has in the file. */
  first: number;
  /** How many paragraphs of the pages below its own it takes in. */
  absorb: number;
  /** The pages shown when it was asked. */
  shown: string;
  /** Set where the pages show the text as the file asked about has it: names them. */
  painted?: string;
  /** The page asked for, in a header or footer. */
  page?: number;
}

export interface TypedAnswer extends AskedAbout {
  texts: string[];
  lines: TypedLines;
  rows: TypedRows;
}

export interface TypedAnswersOptions {
  host: () => Pick<WordHost, "typedLines"> | null;
  /** The version of the file the texts are read in. */
  version: () => string | undefined;
  markup: () => boolean;
  /** The file has another version by now. */
  isStale: (e: unknown) => boolean;
}

interface Wanted {
  q: TypedQuestion;
  about: AskedAbout;
  key: string;
  /** What the file is said to have, as a key. */
  file: string;
}

/** Heights kept of paragraphs as the pages have them. */
const KEPT = 50;

export function typedAnswers(o: TypedAnswersOptions) {
  const last = shallowRef<TypedAnswer | null>(null);
  /** From the first line of paragraphs to the next one's below them, by `AskedAbout.painted`. */
  const heights = new Map<string, number>();
  let next: Wanted | null = null;
  /** The question on its way, and the version it was asked for. */
  let asking: { key: string; file: string; version: string } | null = null;
  /** The question answered last, or refused: for this version of the file, said to have this. */
  let done: { key: string; refused?: { file: string; version: string } } | null = null;
  let stopped = 0;

  /** The caret position does not count: the lines are the same. */
  const keyOf = ({ ask, target }: TypedQuestion, about: AskedAbout) => JSON.stringify([about.first, about.absorb, about.painted ?? null, ask.texts, ask.format ?? null, ask.composing ?? null, ask.breaks, ask.page ?? null, target ?? null]);

  const fileOf = ({ ask }: TypedQuestion) => JSON.stringify([ask.first, ask.count, ask.expected]);
  /** Right after a write a text may be asked for once more with the old one in the file: refused, it is asked again with the one written. */
  const answered = (key: string, file: string) => done?.key === key && (!done.refused || (done.refused.file === file && done.refused.version === o.version()));

  /** Asks `q`, unless the last question asked was the same: the one on its way, whose answer is still to come, else the one before it. */
  function ask(q: TypedQuestion | null, about?: AskedAbout) {
    next = null;
    if (!q || !about) return;
    const [key, file] = [keyOf(q, about), fileOf(q)];
    if (asking ? asking.key === key && asking.file === file && asking.version === o.version() : answered(key, file)) return;
    next = { q, about, key, file };
    void send();
  }

  async function send() {
    if (asking) return;
    const host = o.host();
    const version = o.version();
    if (!next || !host?.typedLines || version === undefined) return void (next = null);
    const { q, about, key, file } = next;
    next = null;
    if (answered(key, file)) return;
    asking = { key, file, version };
    const at = stopped;
    try {
      const lines = decodeTypedLines(await host.typedLines(version, q.ask, o.markup(), q.target));
      if (at !== stopped) return;
      done = { key };
      if (about.painted !== undefined) {
        if (heights.size > KEPT) heights.clear();
        heights.set(about.painted, lines.heightBefore);
      }
      last.value = { ...about, texts: q.ask.texts, lines, rows: rowsOfAnswer(lines, q.ask.texts) };
    } catch (e) {
      if (at !== stopped) return;
      // Asked again once the file has another version, or is said to have another text: a write was just on its way.
      done = { key, refused: { file, version } };
      if (!o.isStale(e) && !(e && typeof e === "object" && "kind" in e)) console.warn("Word typed lines failed:", e);
    } finally {
      if (at === stopped) {
        asking = null;
        if (next) void send();
      }
    }
  }

  return {
    last,
    ask,
    heightOf: (painted: string) => heights.get(painted),
    /** Another file is shown. Its questions do not wait for the one on its way, which a lost drive may never answer. */
    reset() {
      stopped++;
      asking = next = done = last.value = null;
      heights.clear();
    },
  };
}

export type TypedAnswers = ReturnType<typeof typedAnswers>;
