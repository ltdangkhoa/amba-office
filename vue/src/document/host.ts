/**
 * What the views of a document ask of their host in the same way, whatever the format: the file
 * shown, the end of a view, entries of the right-click menu, marks, a place's history, dialogs
 * and fonts. Types only.
 */
import type { Component, CSSProperties, Ref } from "vue";
import type { PlaceHistoryActor, PlaceHistoryBox } from "../history";

/** The file shown. */
export interface DocumentFile {
  /** Equal while the same file is shown. */
  key(): string;
  /** There is a file to read and write. */
  has(): boolean;
  /** Its name, with the extension. */
  name(): string;
  /** The host's version of it; another one lays the file out again. */
  version(): string | number | undefined;
}

/** Text the file does not have, and where in it that was typed. */
export interface OwedText {
  place: string;
  text: string;
}

/** The end of a view: what was typed last is still written while the view, its file or its window goes. */
export interface DocumentClosing {
  /** Writes of this file from a view closed before are still on their way; null when none are. */
  held(): Promise<void> | null;
  /** Runs the last writes of the shown file (`window`: with its window) and keeps what is `owed` after them. */
  lastWrites(job: { run: () => Promise<unknown>; owed: () => OwedText | null }, window: boolean): Promise<void>;
  /** Runs `flush` before the window closes, for as long as the view lives. */
  onWindowClose(flush: () => Promise<unknown> | null): void;
  /** The view's typing: `finish` starts its last writes (null: nothing owed), `leaving` is them. */
  typedBy(typing: { finish: () => Promise<void> | null; leaving: () => Promise<void> | null }): void;
  /** The last writes still running; null while the view is in use. */
  leaving(): Promise<void> | null;
  /** Another file is asked for already; the shown one is still written. */
  isOther(): boolean;
  /** Offers text kept for the file once `ready`; `lines`: the paragraphs it has. */
  offerKept(ready: () => boolean, lines: () => string[]): void;
}

/** An entry of the right-click menu. */
export interface DocumentMenuItem {
  id: string;
  label: string;
  icon?: string;
  disabled?: boolean;
  /** Why the entry is off. */
  hint?: string;
  checked?: boolean;
  children?: DocumentMenuItem[];
  shortcut?: string;
  separatorBefore?: boolean;
  /** Which part of the host's own menu the entry joins. */
  section?: "agent" | "ask";
  run(): void;
}

/** A place in a file the host asks for or hears of. Those of other formats are answered with "unsupported". */
export type DocumentTarget =
  | { kind: "page"; page: number; quote?: string }
  | { kind: "quote"; quote: string }
  | { kind: "heading"; heading: string }
  /** 1-based, in the body. */
  | { kind: "paragraph"; paragraph: number }
  /** By its `w:id`. */
  | { kind: "comment"; comment: string }
  | { kind: "cell"; sheet?: string; range: string }
  | { kind: "slide"; slide: number; quote?: string; shape?: string }
  | { kind: "lines"; from: number; to: number };

/** What became of a place that was asked for. */
export type DocumentTargetResult = "found" | "not_found" | "unsupported";

/** A right-click, or the menu key, on a page, a slide or a comment, client px. */
export interface DocumentMenuRequest {
  x: number;
  y: number;
  place: DocumentTarget;
  /** The selected text, capped. */
  text?: string;
  /** `text` was cut at its cap. */
  textTruncated?: boolean;
  items?: DocumentMenuItem[];
  /** `grouped`: a compact menu with submenus. */
  layout?: "grouped";
}

/** A mark the host draws on a page or a slide, points. */
export interface DocumentHostMark {
  rect: { x: number; y: number; w: number; h: number };
  kind: "agent" | "replay";
  phase?: "old" | "new";
  text?: string;
}

/** The history of a place, shown by the view and filled by the host. */
export interface DocumentPlaceHistory {
  /** The props of `PlaceHistory`; null while the box is closed. */
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  view: Readonly<Ref<{ box: PlaceHistoryBox<any>; title?: string; tip?: string; empty?: string; canUndo?: boolean; actor?: PlaceHistoryActor<any>; style?: CSSProperties } | null>>;
  close(): void;
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  undo(entry: any): void;
}

/** The host's dialog, taken apart. */
export interface DocumentDialog {
  Dialog: Component;
  DialogContent: Component;
  DialogTitle: Component;
  DialogDescription: Component;
}

/** The fonts the host brings for documents. */
export interface DocumentFonts {
  /** Calls `cb` whenever faces asked for have loaded; returns what stops it. */
  onLoaded(cb: () => void): () => void;
  /** Starts loading the faces of a CSS font. */
  request(font: string): void;
}
