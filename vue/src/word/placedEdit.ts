/**
 * Writes whose place comes from the text lines of the pages shown: they go with the name of that
 * layout (`seen`) in place of the file's version. The name is only handed on here. The version alone
 * says whose the file is: trail, file line and undo steps never see the name.
 *
 * Refused because the layout is not the current one any more while the file is still the same (the
 * whole document came after its first pages, the markup view was switched, the tab was closed and the host
 * let go of its layouts before the last write came): nobody wrote, so the write is sent once more with the
 * name of the new layout, when its place is certain there too.
 */
import { watch } from "vue";
import type { DocxPageLayout } from "./types";
import type { WordHost } from "./port";
import { errorOf } from "./editErrors";
import { paragraphTexts } from "./wordDoc";
import { nameOf } from "./wordLines";

/** Longest wait for the pages of the new layout, ms. */
const PAGES_MS = 15_000;

type Call<T> = (host: WordHost, base: string) => Promise<T>;
type Placed<T> = Call<T> & { about?: readonly number[] };

/** Marks a write as one at a place in `paragraphs` of the pages shown. */
export const placed = <T>(paragraphs: readonly number[], call: Call<T>): Call<T> => Object.assign(call, { about: paragraphs });

/** Whether an edit of `paragraphs` in `was` is the same edit in `l`, a layout of the same version. */
export function samePlace(was: DocxPageLayout, l: DocxPageLayout, paragraphs: readonly number[]): boolean {
  if (was.fileVersion !== l.fileVersion) return false;
  const inStory = paragraphs.filter((p) => was.storyBase !== undefined && p >= was.storyBase);
  if (inStory.length && was.storyBase !== l.storyBase) return false;
  if (inStory.some((p) => JSON.stringify(was.stories?.[p - was.storyBase!]) !== JSON.stringify(l.stories?.[p - was.storyBase!]))) return false;
  if (!!was.markup === !!l.markup) return true;
  // Shown with its changes a paragraph has the deleted letters too: its offsets are the same only with the same text.
  const [before, now] = [paragraphTexts(was), paragraphTexts(l)];
  return paragraphs.every((p) => before.get(p) !== undefined && before.get(p)!.text === now.get(p)?.text);
}

export interface PlacedOptions {
  layout: () => DocxPageLayout | null;
  /** True: the layout shown is that of the file as it is now. */
  reload: () => Promise<boolean | void> | boolean | void;
}

/** Sends `call`, based on version `base` and asked for on the pages `shown`. */
export async function sendPlaced<T>(o: PlacedOptions, host: WordHost, call: Call<T>, base: string, shown: DocxPageLayout | null): Promise<T> {
  const { about } = call as Placed<T>;
  if (!about || !shown || shown.fileVersion !== base || nameOf(shown) === base) return call(host, base);
  try {
    return await call(host, nameOf(shown));
  } catch (e) {
    const err = errorOf(e);
    if (err.kind !== "conflict" || err.currentVersion !== base) throw e;
    const l = await layoutAfter(o, shown);
    if (!l || !samePlace(shown, l, about)) throw e;
    return call(host, nameOf(l));
  }
}

/** How often the layout is asked for when another call took over. */
const ASKED = 3;

/** The layout shown once it is another one than `was`, or `was` itself when it is said to be the current one again; null when none comes. */
function layoutAfter(o: PlacedOptions, was: DocxPageLayout): Promise<DocxPageLayout | null> {
  const other = () => {
    const l = o.layout();
    return l && nameOf(l) !== nameOf(was) ? l : null;
  };
  const now = other();
  if (now) return Promise.resolve(now);
  return new Promise((resolve) => {
    let open = true;
    const end = (l: DocxPageLayout | null) => {
      open = false;
      stop();
      clearTimeout(timer);
      resolve(l);
    };
    const stop = watch(o.layout, () => {
      const l = other();
      if (l) end(l);
    });
    const timer = setTimeout(() => end(null), PAGES_MS);
    void (async () => {
      for (let n = 0; n < ASKED && open; n++) if ((await o.reload()) && open) return end(o.layout());
    })();
  });
}
