/**
 * The state typing in the Word page view shares between its parts: the
 * session (the paragraph typed in), the Enters and joins the shown layout does not show yet,
 * and the core functions the join and drawing parts call back (`useWordTyping`).
 */
import type { ShallowRef } from "vue";
import type { DocxFragmentInfo, DocxPageLayout } from "./types";
import type { Aim } from "./caretAim";
import type { EnterFormat } from "./typedFormat";
import type { ParaAddress } from "./storyTarget";
import type { Burst } from "./typingBurst";
import type { Held, TypingHeld } from "./typingHeld";
import type { Seen, TypingSeen } from "./typingSeen";
import type { Sure } from "./typingSure";
import type { WordEditStep } from "./useWordEditor";
import type { WordTypingOptions } from "./typingOptions";

export interface Session {
  paragraph: number;
  /** The text the file has (last read or written) and the typed text. */
  saved: string;
  text: string;
  /** Caret in `text`, code points. */
  caret: number;
  /** A selection inside the paragraph the next key replaces, code points. */
  range: [number, number] | null;
  /** Hyperlinks of `text`, code points: an edit across a link's edge is refused. */
  links: [number, number][];
  /** Fields' results in `text`, code points: an edit into one is refused (typed beside it). */
  fields?: [number, number][];
  /** Page and column breaks of `text`, code points: Backspace right after one or
   * Delete right before it removes it. */
  breaks: number[];
  /** The caret stands before the break at this offset (an edit left it there), not after it. */
  before?: number;
  /** Breaks being removed from the file (moved by the edits typed meanwhile). */
  going?: { at: number }[];
  /** The caret is the session's (false once the user clicked elsewhere: drawn until saved). */
  owned: boolean;
  /** What its keys were pressed for (`caretAim`): they go on in it when the caret is elsewhere by now. */
  aim?: Aim;
  /** Given up without the caret being put elsewhere (the focus went): `aims.moves()` then. As long
   * as that stands, the caret is still the session's. */
  left?: number;
  /** The pending splits this paragraph's text is drawn with, and the Enter that made it. */
  origin?: PendingSplit;
  made?: SplitMark;
  /** The pending join this session's paragraph is drawn with, and the key that made it. */
  via?: PendingJoin;
  joined?: JoinMark;
  /** Made by removing a selection across paragraphs: the key that did it removes nothing more. */
  cut?: boolean;
  /** An input method composes the text that replaces that selection: a refused removal waits for it. */
  composing?: boolean;
  /** That removal's undo step, once written, and whether text was typed over the selection:
   * the text's first write then joins that step (Word undoes "select, type" at once). */
  cutStep?: WordEditStep;
  typedOver?: boolean;
  /** The typing burst its keys belong to (one undo step); none once the caret moved. */
  burst?: Burst;
  /** Whether it is a list item, as told in the pages `l`; an Enter's new paragraph is one when this is. */
  item?: { is: boolean; l: DocxPageLayout | null };
  /** What of its text the user has not seen, and the pages shown when its last Backspace or Delete was pressed
   * (`typingSeen`). */
  seen?: Seen;
  saw?: DocxPageLayout | null;
  /** Its text was refused by the file and is not saved: only the user writes it (`typingHeld`). */
  held?: Held;
  /** What its paragraph number was last certain for (`typingSure`); none for a session an Enter or
   * a join made whose paragraph no pages have shown yet. */
  sure?: Sure;
  /** A paragraph of its story (`id` in the pages) and the address the file has for it; none in the
   * body. The address of `paragraph` is told from it: after an Enter the pages shown still have the
   * next story, or none, at the new number. */
  story?: { id: number; address: ParaAddress };
}

/** One join (or removed selection) not written yet. */
export interface JoinMark {
  failed: boolean;
  /** The file has it. */
  done?: boolean;
  /** The paragraph the key was pressed in (none: a removed selection), the texts joined and the
   * key's direction; `unsplit`: it takes an Enter back. */
  from?: Session;
  a: string;
  b: string;
  dir: 1 | -1;
  unsplit?: boolean;
  /** The paragraph that held only a break and goes with it: the one of `from`, or the other. */
  drop?: "own" | "other";
  /** The removed selection: the paragraphs it is in, tables' too, and the texts of the first and the last, and where in the first one it began. */
  removed?: { count: number; ends: [string, string]; from: number };
}

/** Joins not laid out yet (Backspace, Delete, a removed selection or break paragraph):
 * paragraph `paragraph` of the shown layout is drawn with the session's text, taking in the
 * `count` paragraphs below it. */
export interface PendingJoin {
  paragraph: number;
  count: number;
  /** Writes not answered by the file yet. */
  waiting: number;
}

/** One Enter not written yet: `head` is the pending split's head before it. */
export interface SplitMark {
  head: string;
  /** The file refused this split (or one before it): its paragraph is never written. */
  failed: boolean;
  /** The file has it. */
  done?: boolean;
  /** The session the Enter was pressed in, and its text before the caret. */
  from: Session;
  part: string;
  /** The Enter that made the paragraph this one was pressed in (Backspace undoes
   * an Enter before it is laid out), and that part's links and breaks. */
  prev?: SplitMark;
  links: [number, number][];
  breaks: number[];
  /** The format that is written before the split, and that the split did not follow it (`writeFormat`). */
  format?: EnterFormat;
  stopped?: boolean;
}

/** Splits typed (Enter) that the shown layout does not show yet: paragraph `paragraph` of the
 * shown layout is drawn as `head` (the parts before the session's, each ending in "\n")
 * followed by the session's text. */
export interface PendingSplit {
  paragraph: number;
  head: string;
  /** Splits not answered by the file yet. */
  waiting: number;
}

/** What the session draws as in the shown layout. */
export interface Shown {
  paragraph: number;
  /** Its paragraphs, more than one after an Enter, and all of it with `NEXT_PARAGRAPH` between them. */
  texts: string[];
  text: string;
  caret: number;
  absorb: number;
}

export interface TypingCore {
  o: WordTypingOptions;
  ed: WordTypingOptions["editor"];
  session: ShallowRef<Session | null>;
  composition: ShallowRef<string>;
  /** Layout versions showing paragraph indexes from before a split or join. */
  blocked: Set<string>;
  pending: { split: PendingSplit | null; joining: PendingJoin | null };
  touch(): void;
  /** A session whose paragraph the file never got (a refused split or join before it). */
  dead(s: Session): boolean;
  settle(): void;
  /** Writes the session's unsaved text (beside the input queue). */
  save(): Promise<void>;
  write(s: Session | null): Promise<void>;
  /** Runs `job` in the write chain, after every write asked for so far. */
  chain(job: () => Promise<unknown>): void;
  /** The key the queue is at is not carried out: the ones pressed behind it are not either; `keep`: letters among
   * them are kept to copy. */
  halt(keep?: boolean): void;
  beforeSplit(): boolean;
  beforeJoin(): boolean;
  shown(s: Session): Shown | null;
  /** The paragraph of `s` in the pages shown (`typingSure`); null: not certain, nothing is drawn. */
  shownAt(s: Session): number | null;
  caughtUp(s: Session): boolean;
  layoutText(paragraph: number): string | null;
  paraFrags(paragraph: number): DocxFragmentInfo[];
  /** Layout versions to block once a write that changes paragraph indexes is done. */
  versions(): string[];
  scheduleSave(): void;
  /** The shown layout has the file's newest text; false when it did not come in time. */
  waitFresh(): Promise<boolean>;
  /** Sends one write into the paragraph of `s`; one refused because the file is busy again once it
   * is free. */
  tried<T>(call: () => Promise<T | null>, s?: Session): Promise<T | null>;
  /** The file and the pages as a session about to start finds them. */
  sure(): Sure;
  /** What is known of the file now, for a write or a check about to be sent. */
  sent: TypingHeld["sent"];
  /** Keeps the text typed in `s` and after it, refused by the file; false when there is none. */
  hold: TypingHeld["hold"];
  /** Takes the caret out of a paragraph made after a key the file refused. */
  rescue: TypingHeld["rescue"];
  /** Whether the user saw the paragraph a join takes in, and what is seen of both joined. */
  mayJoin: TypingSeen["mayJoin"];
  joinedSeen: TypingSeen["joined"];
  /** The last write's refusal. */
  why: TypingHeld["why"];
}
