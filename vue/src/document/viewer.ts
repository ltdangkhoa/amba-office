/**
 * An editor that only shows its file, for a host with bars of its own: the option of the three ports, the handle such
 * a host works with, and the lock that lets no write through.
 */
import { computed, getCurrentScope, toValue, watch, type ComputedRef, type MaybeRefOrGetter } from "vue";
import type { FindOptions } from "../text/quote";

/**
 * True: the file is only shown, without any bar, notice or command of the editor. `navigator` keeps the one part that
 * leads through the file: the sheet tabs, the strip of slides, or the side panel with the pages and headings.
 */
export type OfficeViewer = boolean | { navigator?: boolean };

/** The zoom of the file shown. */
export interface OfficeViewZoom {
  /** In percent. */
  readonly percent: number;
  /** The width of the window sets it. */
  readonly fitted: boolean;
  set(percent: number): void;
  /** The next larger (1) or smaller (-1) one. */
  step(direction: 1 | -1): void;
  /** Fits it to the width; null for a workbook, which has no width of its own. */
  readonly fit: (() => void) | null;
}

/** What the file consists of: the sheets that are shown, the pages, or the slides. */
export interface OfficeViewParts {
  readonly count: number;
  /** From 0; -1 while there is none. */
  readonly current: number;
  /** The names of the sheets, the numbers printed on the pages, the titles of the slides. */
  readonly names: readonly string[];
  /** Shows one, from 0. */
  go(index: number): void;
}

/** Find, without a bar. A workbook is searched one sheet at a time. */
export interface OfficeViewFind {
  readonly query: string;
  /** What is found so far. */
  readonly count: number;
  /** There are more than `count`. */
  readonly more: boolean;
  /** From 0; -1 while none is shown. */
  readonly current: number;
  /** What a search can ask for beside its text; null where there is nothing. */
  readonly options: Readonly<Required<FindOptions>> | null;
  /** Searches, marks what it finds and shows the first. Options that are left out stay as they are. */
  search(query: string, options?: FindOptions): void;
  next(): void;
  previous(): void;
  /** No search any more, and no marks. */
  clear(): void;
}

/** Zoom, pages and find of one editor. Everything is read as it is now; in Vue it is reactive. */
export interface OfficeView {
  readonly kind: "sheet" | "word" | "slides";
  readonly zoom: OfficeViewZoom;
  readonly parts: OfficeViewParts;
  readonly find: OfficeViewFind;
  /** Calls `listener` after something of it has changed, until the returned function is called or the editor goes. */
  onChange(listener: () => void): () => void;
}

/** The handle with its `onChange`. Call it in the setup of the editor. */
export function officeView(view: Omit<OfficeView, "onChange">): OfficeView {
  const { zoom, parts, find } = view;
  const scope = getCurrentScope();
  const told = [
    () => zoom.percent, () => zoom.fitted, () => parts.count, () => parts.current, () => parts.names,
    () => find.query, () => find.count, () => find.more, () => find.current, () => find.options?.matchCase, () => find.options?.wholeWord,
  ];
  return { ...view, onChange: (listener) => (scope?.active ? scope.run(() => watch(told, () => listener())) : undefined) ?? (() => {}) };
}

/** What a port says about it. Whether it is a viewer is read once, when the editor is made; `navigator` may change. */
export function viewerOf(port: { viewer?: MaybeRefOrGetter<OfficeViewer | undefined> }): { viewing: boolean; navigator: ComputedRef<boolean> } {
  const navigator = computed(() => {
    const viewer = toValue(port.viewer);
    return typeof viewer === "object" && !!viewer.navigator;
  });
  return { viewing: !!toValue(port.viewer), navigator };
}

/**
 * `calls` of which only the `reads` work: every other one is refused before it reaches the host, also one that is new
 * and not listed yet. A call the host does not have is missing here too.
 */
export function readsOnly<T extends object>(calls: T, reads: Readonly<Partial<Record<string, true>>>): T {
  const refuse = () => Promise.reject({ kind: "invalid", message: "The file is only shown." });
  // An object of its own as the target: one the host froze could not be answered for.
  return new Proxy(Object.create(calls) as T, {
    get(_, key) {
      const call = Reflect.get(calls, key, calls) as unknown;
      return typeof call === "function" && !Object.hasOwn(reads, key) ? refuse : call;
    },
  });
}
