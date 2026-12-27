/**
 * Layout and pages of the Word page view: loads `docx_page_layout`, fetches and
 * decodes the pages asked for (`docx_page`, deduplicated, a bounded cache), and swaps in a new
 * version of the file without a blank frame.
 *
 * A changed `fileVersion` from the host (or a page answered with a conflict) lays the file out
 * again. When Rust reports the same `fileVersion` nothing else happens; otherwise the pages in
 * view are fetched for the new version first (their pictures decoded) and the layout and pages
 * swap together, so the old pages stay painted until the new ones are ready (as the canvas
 * grid's tiles): a page is never cleared first and painted later.
 *
 * While `hold` says so (the user is typing and a layout of the typed text is already due),
 * a new host version of the same file is not laid out: that write is ours and the
 * typing asks for its layout when it pauses, so a burst of saves costs one layout, not one each.
 *
 * Tracked changes: with `markup` on, a document with changes is laid out as "All
 * markup". A file is first asked for in the final view (the layout other readers share);
 * only when it lists changes is the markup view asked for, and later loads of a file that had
 * changes ask for it at once. Turning `markup` on or off swaps the view without a blank frame.
 *
 * Incremental layout: a file is opened with its first pages (`FIRST_PAGES`, laid out ahead by
 * the host; the rest stand in as placeholder pages of the last page's size) and the whole layout
 * follows at once as an update. A new version comes as an update of the layout held
 * (`docx_page_layout_update`): only changed pages are sent, fetched and repainted, and the
 * decoded pages that did not change stay. A host that does not answer updates gets the whole
 * layout asked for as before.
 *
 * A page comes with its lines and links; they are held for exactly the
 * layout shown and change in the same step as it. A page of another layout is asked for again.
 * A page whose lines cannot be had or read is drawn without them: it can be read, not edited, and
 * is fetched anew with the next layout.
 */
import { getCurrentScope, onScopeDispose, ref, shallowRef, watch, type Ref } from "vue";
import { decodeDisplayList, type DisplayList } from "amba-office-render";
import { pictures } from "./pictures";
import type { WordHost, WordPort } from "./port";
import type { DocxLayoutUpdate, DocxPageLayout } from "./types";
import { applyLayoutUpdate, withPlaceholders } from "./layoutDelta";
import { decodeLinkedPage, heldPages, type LinkedPage, type LinkedPages } from "./textLines";
import { countedAsWritten, layoutChange, nameOf } from "./wordLines";

/** Decoded pages kept beyond those in view. */
export const PAGE_CACHE = 16;
/** Pages an opened file shows before the rest of it is laid out. */
export const FIRST_PAGES = 3;

export interface WordPagesOptions {
  /** The file and its host. While the view goes away but still writes what was typed
   * (`closing.leaving`), the layout and pages are kept until that is done. */
  port: Pick<WordPort, "file" | "host" | "errorText" | "isStale" | "closing" | "live">;
  /** Pages to have decoded now (in view ±1). */
  wanted: () => number[];
  /** A host version change of the same file waits for the next `reload()`. */
  hold?: () => boolean;
  /** Lay out tracked changes as "All markup". */
  markup?: () => boolean;
}

/** A page as it was fetched; `linked`: its text lines, null when it came without. */
interface Fetched {
  list: DisplayList;
  linked: LinkedPage | null;
}

/** The host answered with a page of another layout than the one it was asked for. */
const OTHER_LAYOUT = new Error("a page of another layout");

/** Whether a refused read says that the file is too large or too long, took too long, was cancelled or cannot be read:
 * the whole layout would be refused the same. */
function isFinal(e: unknown): boolean {
  const { code, message } = (typeof e === "object" && e ? e : {}) as { code?: unknown; message?: unknown };
  return /too[ _](large|long|old)|time[ _]?out|timed[ _]out|cancell?ed|unreadable|corrupt/i.test(String(code || message || e));
}

export function useWordPages(o: WordPagesOptions) {
  const { port } = o;
  const layout = shallowRef<DocxPageLayout | null>(null);
  /** Decoded pages of `layout`'s version. Replaced (not mutated) so views update. */
  const lists = shallowRef<Map<number, DisplayList>>(new Map());
  const loading = ref(false);
  /** The first layout failed: the host may show another view instead. */
  const error: Ref<string | null> = ref(null);

  let pending = new Map<number, Promise<void>>();
  let loadSeq = 0;
  let shownKey = "";
  let reloadedFor: DocxPageLayout | null = null;
  /** The layout that was still the current one after its pages were refused: they are drawn without lines. */
  let bareFor: DocxPageLayout | null = null;
  /** The layout whose pages were refused before they were shown: asked for anew once, not for ever. */
  let refused: string | null = null;
  /** The file shown last had tracked changes: ask for the markup view first. */
  let hadChanges = false;
  /** The host's layout behind `layout` (without placeholder pages): what updates patch. */
  let held: DocxPageLayout | null = null;
  /** The text lines of the pages of `layout`. */
  const lines = heldPages();
  const isStale = (e: unknown) => e === OTHER_LAYOUT || port.isStale(e);
  const shown = (l: DocxPageLayout) => withPlaceholders(countedAsWritten(l));

  async function fetchLined(host: WordHost, l: DocxPageLayout, page: number): Promise<Fetched> {
    const { page: drawn, linked } = decodeLinkedPage(await host.page(page, nameOf(l), !!l.markup, true));
    if (linked.generation !== l.generation || linked.fileVersion !== l.fileVersion || linked.page !== page) throw OTHER_LAYOUT;
    return { list: decodeDisplayList(drawn), linked };
  }

  /** `last`: it was refused before and the layout is still the current one, so its lines will not come. */
  async function fetchPage(host: WordHost, l: DocxPageLayout, page: number, last: boolean): Promise<Fetched> {
    const got = await fetchLined(host, l, page).catch(async (e): Promise<Fetched> => {
      if (isStale(e) && !last) throw e;
      const list = decodeDisplayList(await host.page(page, nameOf(l), !!l.markup, false));
      console.warn(`Word page ${page + 1} is shown without its text lines:`, port.errorText(e));
      return { list, linked: null };
    });
    port.live?.page(got.list);
    return got;
  }

  /** Shows these pages; the pictures of those that are not among them any more go. */
  function show(next: Map<number, DisplayList>) {
    const stay = new Set(next.values());
    const out = [...lists.value.values()].filter((list) => !stay.has(list));
    lists.value = next;
    pictures.drop(out);
  }

  function trim(map: Map<number, DisplayList>, keep: number[], asked: number): Map<number, DisplayList> {
    if (map.size <= PAGE_CACHE + keep.length) return map;
    const lo = Math.min(...keep);
    const hi = Math.max(...keep);
    const dist = (p: number) => (p === asked ? 0 : p < lo ? lo - p : p > hi ? p - hi : 0);
    const pages = [...map.keys()].sort((a, b) => dist(a) - dist(b));
    const stay = pages.slice(0, PAGE_CACHE + keep.length);
    for (const p of pages.slice(stay.length)) lines.drop(p);
    return new Map(stay.map((p) => [p, map.get(p)!]));
  }

  function dropLines() {
    for (let p = 0; p < lines.pageCount; p++) lines.drop(p);
  }

  /** The text lines of the pages shown. Reads what the views watch. */
  const linked: LinkedPages = (page) => (lists.value.has(page) ? lines.pages(page) : null);
  /** Whether `page` is drawn without the lines that belong to it. */
  const unlined = (page: number): boolean => lists.value.has(page) && !linked(page);
  /** The name of the layout those lines are of: to be taken together with a place. */
  const seen = (): string | null => lines.seen;

  /** Fetches the wanted pages of the shown layout that are not decoded or on their way. */
  function ensure(pages = o.wanted()) {
    const l = layout.value;
    const host = port.host();
    if (!l || !host) return;
    const laid = held && held.fileVersion === l.fileVersion ? held.pageCount : l.pageCount;
    for (const page of pages) {
      if (page < 0 || page >= laid || lists.value.has(page) || pending.has(page)) continue;
      const mine = pending;
      const job = fetchPage(host, l, page, bareFor === l)
        .then(({ list, linked }) => {
          if (layout.value !== l) return;
          if (linked) lines.add(linked);
          const next = new Map(lists.value);
          next.set(page, list);
          show(trim(next, o.wanted(), page));
        })
        .catch((e) => {
          if (layout.value !== l) return;
          if (isStale(e)) {
            // One new layout for all the pages of this version that answered a conflict.
            if (reloadedFor !== l) {
              reloadedFor = l;
              void load().then(() => {
                if (layout.value !== l) return;
                bareFor = l;
                ensure();
              });
            }
          } else console.warn(`Word page ${page + 1} could not be drawn:`, port.errorText(e));
        })
        .finally(() => {
          if (mine.get(page) === job) mine.delete(page);
        });
      pending.set(page, job);
    }
  }

  /** A version came while `hold` said to wait, and nothing was laid out since. */
  let owed = false;

  /** Lays the file out as it is now; true when the layout shown is that one, false when another call took over or it failed. */
  async function load(): Promise<boolean> {
    const seq = ++loadSeq;
    owed = false;
    const host = port.host();
    const key = port.file.key();
    const fresh = key !== shownKey || !layout.value;
    if (fresh) {
      layout.value = null;
      show(new Map());
      pending = new Map();
      shownKey = "";
      error.value = null;
      hadChanges = false;
      held = null;
      dropLines();
    }
    if (!host) return false;
    if (fresh) loading.value = true;
    // Closed a moment ago and still being written: shown once the file has its last text.
    const lastWrites = port.closing.leaving() ? null : port.closing.held();
    if (lastWrites) {
      await lastWrites;
      if (seq !== loadSeq) return false;
    }
    try {
      const markup = !!o.markup?.();
      const asMarkup = markup && hadChanges;
      const whole = () => host.layout(asMarkup, true);
      const base = held;
      // The host names what became of the pages it knew of. One that comes after this is not among them: its links may be old.
      const before = lists.value;
      const late = () => [...lists.value].filter(([p, list]) => before.get(p) !== list).map(([p]) => p);
      let update: DocxLayoutUpdate | null = null;
      let l: DocxPageLayout;
      if (fresh) l = await host.firstPages(FIRST_PAGES, asMarkup, true).catch(whole);
      else if (base && !!base.markup === asMarkup) {
        update = await host.layoutUpdate(nameOf(base), !!base.partial, asMarkup, true).catch((e) => {
          if (base.partial && isFinal(e)) throw e;
          return null;
        });
        // Lines are held for one layout: an update of another one cannot be laid over them.
        if (update?.kind === "delta" && update.baseVersion !== nameOf(base)) update = null;
        l = update ? applyLayoutUpdate(base, update) : await whole();
      } else l = await whole();
      if (seq !== loadSeq) return false;
      port.live?.layout(l);
      if (markup && !l.markup && l.revisions?.length) {
        update = null;
        l = await host.layout(true, true);
        if (seq !== loadSeq) return false;
      }
      hadChanges = !!l.revisions?.length;
      if (!fresh && base && l.fileVersion === base.fileVersion && !!l.markup === !!base.markup && !!l.partial === !!base.partial && nameOf(l) === nameOf(base)) return true;
      if (fresh) {
        held = l;
        lines.update(layoutChange(l, null));
        layout.value = shown(l);
        shownKey = key;
        ensure();
        // The rest of a file shown by its first pages: laid out by now or soon.
        if (l.partial) void load();
        return true;
      }
      // Same file, new version: the old pages stay until the new ones in view are decoded. After
      // an update, unchanged pages keep their decoded lists and only changed ones are fetched.
      const delta: Extract<DocxLayoutUpdate, { kind: "delta" }> | null = update?.kind === "delta" && base && !!l.markup === !!base.markup ? update : null;
      const changed = delta && new Set([...delta.changed, ...(delta.relinked ?? []), ...late()]);
      const next = new Map<number, DisplayList>();
      if (changed) for (const [p, list] of lists.value) if (p < l.pageCount && !changed.has(p) && lines.pages(p)) next.set(p, list);
      const wanted = o.wanted().filter((p) => p >= 0 && p < l.pageCount && !next.has(p));
      const last = refused === nameOf(l);
      const results = await Promise.allSettled(wanted.map((p) => fetchPage(host, l, p, last)));
      if (seq !== loadSeq) return false;
      if (results.some((r) => r.status === "rejected" && isStale(r.reason))) {
        if (last) {
          console.warn("The pages of a changed Word file are refused though its layout is said to be current");
          return false;
        }
        refused = nameOf(l);
        return load();
      }
      refused = null;
      const fetched: Fetched[] = [];
      results.forEach((r, i) => {
        if (r.status === "fulfilled") {
          next.set(wanted[i], r.value.list);
          fetched.push(r.value);
        }
      });
      // Their pictures decoded too: the new pages are painted whole in the frame they swap in.
      await Promise.all(fetched.map((f) => pictures.decode(f.list)));
      if (seq !== loadSeq) {
        pictures.drop(fetched.map((f) => f.list));
        return false;
      }
      pending = new Map();
      held = l;
      lines.update(layoutChange(l, delta && { ...delta, relinked: [...(delta.relinked ?? []), ...late()] }));
      for (const f of fetched) if (f.linked) lines.add(f.linked);
      layout.value = shown(l);
      show(next);
      ensure();
      return true;
    } catch (e) {
      if (seq !== loadSeq) return false;
      if (fresh || held?.partial) {
        // The first pages alone are not the file.
        layout.value = null;
        show(new Map());
        held = null;
        dropLines();
        error.value = port.errorText(e);
      }
      else console.warn("Failed to lay out the changed Word file again:", port.errorText(e));
      return false;
    } finally {
      if (seq === loadSeq) loading.value = false;
    }
  }

  watch(
    () => JSON.stringify([port.file.key(), port.file.version() ?? null]),
    (now, before) => {
      const sameFile = before !== undefined && JSON.parse(now)[0] === JSON.parse(before)[0];
      if (sameFile && layout.value && o.hold?.()) return void (owed = true);
      void load();
    },
    { immediate: true },
  );
  // A view switch lays out again only when the document has changes (else both are the same).
  watch(
    () => !!o.markup?.(),
    (on) => {
      const l = layout.value;
      if (l && (hadChanges || !!l.markup !== on)) void load();
    },
  );

  // The view closed: answers still on their way are dropped and the decoded pages (and their
  // bitmaps) are let go at once, or as soon as the text typed last is written.
  if (getCurrentScope()) {
    const free = () => {
      loadSeq++;
      pending = new Map();
      show(new Map());
      layout.value = null;
      held = reloadedFor = bareFor = null;
      dropLines();
    };
    onScopeDispose(() => {
      const last = port.closing.leaving();
      if (last) void last.then(free);
      else free();
    });
  }

  return { layout, lists, loading, error, ensure, reload: load, owed: () => owed, linked, unlined, seen };
}
