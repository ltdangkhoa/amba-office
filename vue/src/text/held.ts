/** The loaded pages of one layout, kept over its updates. What an update changed is not loaded until it comes again. */
import type { LinkedPage, LinkedPages } from "./lines";

export interface LaidOut {
  generation: number;
  fileVersion: string;
  /** The name the layout goes by. It is kept as it came: never read, never made here, compared for equality only. */
  seen: string;
  pageCount: number;
}

/** A new layout: whole, or what became of the one that goes by `baseVersion`. */
export type LayoutChange =
  | { kind: "full"; layout: LaidOut }
  /** `relinked` pages look the same, but the links on them are others. */
  | { kind: "delta"; baseVersion: string; changed: readonly number[]; relinked: readonly number[]; layout: LaidOut };

export interface HeldPages {
  /** For the lookups: null while a page is not loaded. */
  readonly pages: LinkedPages;
  readonly pageCount: number;
  /**
   * The name of the layout held now; null before the first one. An edit sends it along, and is
   * refused when it is no longer the current one. Take it at the same time as the place the edit
   * goes to: a place of the layout before with this of the next one is written somewhere else.
   */
  readonly seen: string | null;
  /**
   * Takes a new layout. False when it does not follow on the one held: nothing is changed then, and
   * the whole layout is to be asked for. A `TextPlace` of before holds no longer; `placeOf`
   * finds it again.
   */
  update(change: LayoutChange): boolean;
  /** Takes a page that was fetched. False when it is of another layout: it is to be asked for again. */
  add(page: LinkedPage): boolean;
  /** Lets a page go that is no longer needed. */
  drop(page: number): void;
}

export function heldPages(): HeldPages {
  const held = new Map<number, LinkedPage>();
  let now: LaidOut | null = null;
  return {
    pages: (page) => held.get(page) ?? null,
    get pageCount() {
      return now?.pageCount ?? 0;
    },
    get seen() {
      return now?.seen ?? null;
    },
    update(change) {
      if (change.kind === "full") held.clear();
      else if (change.baseVersion !== now?.seen) return false;
      else for (const page of [...change.changed, ...change.relinked]) held.delete(page);
      const { generation, fileVersion, seen, pageCount } = change.layout;
      now = { generation, fileVersion, seen, pageCount };
      for (const page of held.keys()) if (page >= pageCount) held.delete(page);
      return true;
    },
    add(page) {
      if (page.generation !== now?.generation || page.fileVersion !== now.fileVersion || page.page >= now.pageCount) return false;
      held.set(page.page, page);
      return true;
    },
    drop: (page) => void held.delete(page),
  };
}
