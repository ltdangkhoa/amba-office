/**
 * Header and footer editing in the Word page view. A double click in the
 * header or footer band of a page enters header/footer mode, as in Word: the body is dimmed and
 * only the headers' and footers' paragraphs take the pointer and the caret; Esc, or a double
 * click in the body, leaves it. Typing there is the body's typing (`useWordTyping`) on story
 * paragraph ids (`storyTarget`): a header is drawn on every page that uses it, so its typed text
 * shows on all of them at once and the pages lay out again together.
 *
 * A file with no header (or footer) gets one from a double click in the empty top (bottom) margin of
 * a page (the first-page or even-page one where the page uses that set), or from the bar's menu: `create` writes it, then `enterPart` waits for the layout that
 * shows the new part, enters the mode and puts the caret in its empty paragraph.
 *
 * Text boxes need no mode: a click inside one puts the caret there (`visibleFragments` lists
 * their paragraphs before the body text they float over). Nor do footnotes and endnotes: a click
 * on their text where the page draws it places the caret in the note.
 */
import { ref, shallowRef, watch, type Ref } from "vue";
import type { WordTextKey } from "./wordMessages";
import type { DocxPageLayout, DocxFragmentInfo, DocxHfType } from "./types";
import type { Aim } from "./caretAim";
import type { PendingCaret } from "./useWordEditor";
import { isHeaderFooter, isNote, storyAt, visibleFragments } from "./storyTarget";
import type { useWordSelection } from "./useWordSelection";
import { fragmentsOnPage, paragraphTexts } from "./wordDoc";

/** Points around the header or footer text still counted as its band. */
const BAND_SLACK = 8;
/** Points from the page's top or bottom edge that count as its margin when a file has no header or footer there. */
const EMPTY_BAND = 54;

export interface WordStoriesOptions {
  layout: () => DocxPageLayout | null;
  bodyRef: Ref<HTMLElement | null>;
  scale: () => number;
  /** The file takes typing. */
  editable: () => boolean;
  /** Writes what was typed before the mode changes. */
  release: () => void;
  focusViewer: () => void;
  selection: () => ReturnType<typeof useWordSelection>;
  notify: (key: WordTextKey, warn?: boolean, params?: Record<string, string>, tip?: WordTextKey) => void;
  /** Writes a default header or footer of `section` (1-based) into a file that has none. */
  create: (kind: "header" | "footer", section: number, type: DocxHfType) => unknown;
  /** Asks the editor to put the caret at a place once the layout of `version` is shown. */
  setPendingCaret: (c: PendingCaret, aim?: Aim) => void;
  /** Whether the caret is still where the header was asked for (`caretAim`). */
  current?: (aim?: Aim) => boolean;
  /** The pages shown are the newest file. */
  newest?: () => boolean;
  /** Runs `job`, which puts the caret where the new header leaves it: no move of the user's. */
  quietly?: (job: () => void) => void;
}

export function useWordStories(o: WordStoriesOptions) {
  /** Header/footer mode: the body is dimmed and only headers and footers take the caret. */
  const hfMode = ref(false);

  /** The fragments the pointer and the caret see on `page` in the current mode. */
  function fragmentsOf(page: number): DocxFragmentInfo[] {
    const l = o.layout();
    return l ? visibleFragments(l, page, fragmentsOnPage(l, page), hfMode.value) : [];
  }

  /** The header and footer fragments drawn on `page`. */
  function bandFragments(page: number) {
    const l = o.layout();
    const all = l ? fragmentsOnPage(l, page) : [];
    const hf = (kind: "header" | "footer") => all.filter((f) => storyAt(l, f.paragraph)?.kind === kind);
    // Notes are drawn inside the body's area: a double click on one is not the empty margin.
    const body = all.filter((f) => {
      const s = storyAt(l, f.paragraph);
      return !s || isNote(s);
    });
    return { header: hf("header"), footer: hf("footer"), body };
  }

  /** Whether page point `y` is in the header band (above the body) or the footer band (below it). */
  function bandAt(page: number, y: number): "header" | "footer" | null {
    const l = o.layout();
    const h = l?.pages[page]?.height ?? 0;
    const { header, footer, body } = bandFragments(page);
    if (footer.length && y >= Math.min(...footer.map((f) => f.rect.y)) - BAND_SLACK && y > h / 2) return "footer";
    const bodyTop = body.length ? Math.min(...body.map((f) => f.rect.y)) : h / 2;
    if (header.length && y < Math.min(bodyTop, h / 2) - 1) return "header";
    return null;
  }

  /** The empty top or bottom margin at page point `y` of a page that has no header (footer) drawn. */
  function emptyBandAt(page: number, y: number): "header" | "footer" | null {
    const l = o.layout();
    const h = l?.pages[page]?.height ?? 0;
    if (!l || !h) return null;
    const { header, footer, body } = bandFragments(page);
    const bodyTop = body.length ? Math.min(...body.map((f) => f.rect.y)) : h / 2;
    const bodyBottom = body.length ? Math.max(...body.map((f) => f.rect.y + f.rect.h)) : h / 2;
    if (!header.length && y < Math.min(EMPTY_BAND, bodyTop - 1)) return "header";
    if (!footer.length && y > Math.max(h - EMPTY_BAND, bodyBottom + 1)) return "footer";
    return null;
  }

  /** A header or footer just created in `part`: entered, caret in its first paragraph, once the layout of `version` is shown. */
  const pendingEnter = shallowRef<{ part: string; version: string; aim?: Aim } | null>(null);
  function tryEnter() {
    const p = pendingEnter.value;
    const l = o.layout();
    // Someone else may have written before its pages came: theirs show it as well.
    if (!p || !l || (l.fileVersion !== p.version && !o.newest?.())) return;
    pendingEnter.value = null;
    const i = l.stories?.findIndex((s) => s.part === p.part && s.index === 0) ?? -1;
    if (i < 0 || l.storyBase === undefined || (l.fileVersion !== p.version && paragraphTexts(l).get(l.storyBase + i)?.text)) return;
    const caret = { paragraph: l.storyBase + i, offset: 0, version: l.fileVersion };
    const put = () => (p.aim ? o.setPendingCaret(caret, p.aim) : o.setPendingCaret(caret));
    // The user put the caret elsewhere since: only the keys pressed before that go into it.
    if (!(o.current?.(p.aim) ?? true)) return put();
    o.release();
    (o.quietly ?? ((job) => job()))(() => o.selection().clear());
    hfMode.value = true;
    o.notify("word_hf_enter", false, undefined, "word_hf_tip");
    put();
    o.focusViewer();
  }
  watch(
    () => o.layout(),
    (l) => {
      // The last header was undone: there is only the body.
      if (l && !l.partial && hfMode.value && !l.stories?.some(isHeaderFooter)) hfMode.value = false;
      tryEnter();
    },
  );
  function enterPart(part: string, version: string, aim?: Aim) {
    pendingEnter.value = { part, version, aim };
    tryEnter();
  }

  /** The dimmed body's box on `page` as percentages of the page: between the header and the footer. */
  function dimStyle(page: number): Record<string, string> | null {
    const l = o.layout();
    if (!hfMode.value || !l) return null;
    const h = l.pages[page]?.height || 1;
    const { header, footer } = bandFragments(page);
    const top = header.length ? Math.max(...header.map((f) => f.rect.y + f.rect.h)) + BAND_SLACK / 2 : 0;
    const bottom = footer.length ? Math.min(...footer.map((f) => f.rect.y)) - BAND_SLACK / 2 : h;
    return { top: `${(top / h) * 100}%`, height: `${(Math.max(0, bottom - top) / h) * 100}%` };
  }

  function pointOf(e: MouseEvent, page: number): { x: number; y: number } | null {
    const el = o.bodyRef.value?.querySelector<HTMLElement>(`.wpv-page[data-page="${page}"]`);
    if (!el) return null;
    const r = el.getBoundingClientRect();
    return { x: (e.clientX - r.left) / o.scale(), y: (e.clientY - r.top) / o.scale() };
  }

  function exit() {
    if (!hfMode.value) return;
    o.release();
    o.selection().clear();
    hfMode.value = false;
  }

  /** A double click on `page`: in a header or footer band it enters the mode (the caret goes to
   * the click), in the body it leaves it. */
  function onDblClick(e: MouseEvent, page: number) {
    const pt = pointOf(e, page);
    if (!pt) return;
    const band = bandAt(page, pt.y);
    if (hfMode.value) {
      if (!band) exit();
      return;
    }
    if (!band && o.editable()) {
      const empty = emptyBandAt(page, pt.y);
      if (empty) {
        // The page's own header: a first page of a "different first page" section, or an even page.
        const slot = o.layout()?.pages[page]?.hfSlot ?? 0;
        o.create(empty, (o.layout()?.pages[page]?.section ?? 0) + 1, slot === 1 ? "first" : slot === 2 ? "even" : "default");
      }
    }
    if (!band || !o.editable()) return;
    o.release();
    o.selection().clear();
    hfMode.value = true;
    o.notify("word_hf_enter", false, undefined, "word_hf_tip");
    // The click that entered places the caret once the page takes only header text.
    queueMicrotask(() => {
      const sel = o.selection();
      sel.start(page, pt.x, pt.y, false);
      sel.end();
      o.focusViewer();
    });
  }

  /** A write (an undo, mostly) leaves the caret in `paragraph`: the mode is the one that shows it. */
  function modeFor(paragraph: number) {
    hfMode.value = isHeaderFooter(storyAt(o.layout(), paragraph));
  }

  /** Esc: leaves the mode; false when it was not on. */
  function onEscape(): boolean {
    if (!hfMode.value) return false;
    exit();
    return true;
  }

  return { hfMode, fragmentsOf, dimStyle, onDblClick, onEscape, exit, enterPart, modeFor, isHeaderFooterParagraph: (p: number) => isHeaderFooter(storyAt(o.layout(), p)) };
}
