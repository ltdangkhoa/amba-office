/**
 * Select all (⌘A / Ctrl+A) and the edit items of the Word right-click menu: Cut, Copy,
 * Paste, Select all, and with a selection the bar's Bold / Italic / Underline and alignment.
 * Every item goes through the paths the keys already use (typing for Cut and Paste, the format
 * bar's `run` for formatting), so refusals show their notice there.
 */
import type { DocxPageLayout, DocxFragmentInfo } from "./types";
import type { WordMenuItem } from "./port";
import type { WordTextKey } from "./wordMessages";
import { END, caretParagraphOffset, compareDocCarets, type DocCaret } from "./caretNav";
import { lineParagraph, type PageText } from "./pageText";
import { storyKey } from "./storyTarget";
import type { useWordSelection } from "./useWordSelection";
import type { useWordTyping } from "./useWordTyping";
import type { useWordFormat } from "./useWordFormat";
import type { useWordEditor } from "./useWordEditor";

export interface SelectAllInput {
  layout: DocxPageLayout | null;
  pageCount: number;
  textOf: (page: number) => PageText | null;
  fragmentsOf: (page: number) => DocxFragmentInfo[];
  /** The caret (the selection's focus); null while there is none. */
  caret: DocCaret | null;
  /** Header and footer mode: only those stories are on the pages. */
  headerFooterMode: boolean;
}

/**
 * The ends of "select all" for the story the caret is in: the body (every page) or, in a header,
 * footer, note or text box, only that story on the caret's page. Without a caret the body.
 * Null when there is nothing to select.
 */
export function selectAllRange(i: SelectAllInput): [DocCaret, DocCaret] | null {
  const { layout: l, pageCount: n } = i;
  if (!l || n <= 0) return null;
  const keyOf = (page: number, line: number): string | null => {
    const pt = i.textOf(page);
    const ln = pt?.lines[line];
    const p = ln ? lineParagraph(ln, i.fragmentsOf(page)) : null;
    return p === null ? null : storyKey(l, p);
  };
  const linesOf = (page: number, key: string): number[] => {
    const pt = i.textOf(page);
    const out: number[] = [];
    pt?.lines.forEach((_, line) => keyOf(page, line) === key && out.push(line));
    return out;
  };
  const caretKey = i.caret ? keyOf(i.caret.page, i.caret.line) : null;

  // Inside a story that is not the body: that story on the caret's page.
  if (i.caret && caretKey) {
    const lines = linesOf(i.caret.page, caretKey);
    if (!lines.length) return null;
    return [
      { page: i.caret.page, line: lines[0], index: 0 },
      { page: i.caret.page, line: lines[lines.length - 1], index: END },
    ];
  }
  if (i.headerFooterMode) return null;

  // The body: first to last body line (notes and boxes of a page are not part of it).
  if (!l.stories?.length) {
    const last = n - 1;
    const pt = i.textOf(last);
    const end: DocCaret = pt ? (pt.lines.length ? { page: last, line: pt.lines.length - 1, index: END } : { page: last, line: 0, index: 0 }) : { page: last, line: END, index: END };
    return [{ page: 0, line: 0, index: 0 }, end];
  }
  let from: DocCaret | null = null;
  for (let p = 0; p < n && !from; p++) {
    if (!i.textOf(p)) from = { page: p, line: 0, index: 0 };
    else {
      const lines = linesOf(p, "");
      if (lines.length) from = { page: p, line: lines[0], index: 0 };
    }
  }
  let to: DocCaret | null = null;
  for (let p = n - 1; p >= 0 && !to; p--) {
    if (!i.textOf(p)) to = { page: p, line: END, index: END };
    else {
      const lines = linesOf(p, "");
      if (lines.length) to = { page: p, line: lines[lines.length - 1], index: END };
    }
  }
  return from && to && compareDocCarets(from, to) <= 0 ? [from, to] : null;
}

const ALIGNS: Array<[string, string, string]> = [
  ["left", "mdi:format-align-left", "fmt_align_left"],
  ["center", "mdi:format-align-center", "fmt_align_center"],
  ["right", "mdi:format-align-right", "fmt_align_right"],
  ["justify", "mdi:format-align-justify", "wfmt_align_justify"],
];

export interface WordMenuOptions {
  layout: () => DocxPageLayout | null;
  pageCount: () => number;
  textOf: (page: number) => PageText | null;
  fragmentsOf: (page: number) => DocxFragmentInfo[];
  hfMode: () => boolean;
  selection: ReturnType<typeof useWordSelection>;
  typing: ReturnType<typeof useWordTyping>;
  fmt: ReturnType<typeof useWordFormat>;
  editor: ReturnType<typeof useWordEditor>;
  /** The caret the selection's focus is at. */
  caret: () => DocCaret | null;
  /** The selection to the clipboard; false when it refused. */
  copy: () => Promise<boolean>;
  focusViewer: () => void;
  touchCaret: () => void;
  emitPlace: (place: ReturnType<typeof useWordSelection>["place"]["value"]) => void;
  t: (key: WordTextKey, params?: Record<string, string | number>) => string;
}

/** Longest wait for the clipboard, ms: the keys pressed after a cut wait as well. */
const COPY_MS = 3000;

export function useWordMenu(o: WordMenuOptions) {
  const { selection, typing, editor } = o;
  const mac = typeof navigator !== "undefined" && /mac/i.test(navigator.platform || navigator.userAgent || "");
  const mod = mac ? "⌘" : "Ctrl+";

  function pickAll(): boolean {
    const r = selectAllRange({ layout: o.layout(), pageCount: o.pageCount(), textOf: o.textOf, fragmentsOf: o.fragmentsOf, caret: o.caret(), headerFooterMode: o.hfMode() });
    if (!r) return false;
    selection.setFocus(r[0], false);
    selection.setFocus(r[1], true);
    selection.normalize();
    return true;
  }

  /** The story the caret is in ("": the body); null without a caret. */
  function here(): string | null {
    const c = o.caret();
    const p = c && caretParagraphOffset(o.textOf(c.page), c, o.fragmentsOf(c.page));
    return p && storyKey(o.layout(), p.paragraph);
  }

  /** ⌘A: selects the story the caret is in; false when there is nothing to select. */
  function selectAll(): boolean {
    // What was typed is written first, as a click does, so the range reaches a fresh session.
    typing.release();
    const [was, story] = [o.layout(), here()];
    if (!pickAll()) return false;
    // An Enter whose pages are still to come made a paragraph these do not have: selected again on the new
    // ones, before the next key; not where someone else's text came with them, or the caret is in another story.
    if (editor.editable.value && !typing.session.value?.held)
      void typing.exclusive(async () => {
        const l = o.layout();
        if (l === was || !editor.aims.current() || !editor.onlyOwn(was, l) || here() !== story) return;
        editor.aims.quietly(pickAll);
      });
    o.touchCaret();
    o.emitPlace(selection.place.value);
    return true;
  }

  /** Whether the clipboard took the selection. */
  function copied(): Promise<boolean> {
    const late = new Promise<boolean>((done) => setTimeout(() => done(false), COPY_MS));
    return Promise.race([o.copy().catch(() => false), late]);
  }

  /** ⌘C: a clipboard that does not take it is said. */
  async function copy() {
    if (selection.text.value && !(await copied())) editor.notify("office_kept_copy_failed", true);
  }

  /** ⌘X: copied, then removed as Delete removes a selection, in the turn it was pressed; not copied, it stays. */
  function cut() {
    if (!editor.editable.value || !selection.text.value) return;
    selection.onlyWord();
    typing.remove(-1, "char", copied());
  }

  async function paste() {
    let text = "";
    const aim = editor.aims.now();
    try {
      text = await navigator.clipboard.readText();
    } catch {
      return editor.notify("word_paste_denied", true);
    }
    if (!text) return editor.notify("canvas_paste_empty");
    typing.paste(text, "", aim);
  }

  /** The edit items of the right-click menu. */
  function items(): WordMenuItem[] {
    const can = editor.editable.value && !editor.readOnly.value;
    const hasSel = !!selection.text.value;
    // A locked file offers only what does not edit.
    if (editor.locked.value) {
      return [
        { id: "copy", label: o.t("canvas_menu_copy"), icon: "mdi:content-copy", shortcut: `${mod}C`, disabled: !hasSel, run: () => void copy() },
        { id: "select-all", label: o.t("btn_select_all"), icon: "mdi:select-all", shortcut: `${mod}A`, run: () => void selectAll() },
      ];
    }
    const out: WordMenuItem[] = [
      { id: "cut", label: o.t("canvas_menu_cut"), icon: "mdi:content-cut", shortcut: `${mod}X`, disabled: !can || !hasSel, run: cut },
      { id: "copy", label: o.t("canvas_menu_copy"), icon: "mdi:content-copy", shortcut: `${mod}C`, disabled: !hasSel, run: () => void copy() },
      { id: "paste", label: o.t("canvas_menu_paste"), icon: "mdi:content-paste", shortcut: `${mod}V`, disabled: !can, run: () => void paste() },
      { id: "select-all", label: o.t("btn_select_all"), icon: "mdi:select-all", shortcut: `${mod}A`, run: () => void selectAll() },
    ];
    if (editor.editable.value && hasSel) {
      const f = o.fmt.format.value;
      const fmt = (id: string, value?: string) => () => void o.fmt.run(id, value).then(() => o.focusViewer());
      out.push(
        { id: "fmt-bold", label: o.t("fmt_bold"), icon: "mdi:format-bold", shortcut: `${mod}B`, checked: !!f?.bold, disabled: !can, separatorBefore: true, run: fmt("bold") },
        { id: "fmt-italic", label: o.t("fmt_italic"), icon: "mdi:format-italic", shortcut: `${mod}I`, checked: !!f?.italic, disabled: !can, run: fmt("italic") },
        { id: "fmt-underline", label: o.t("fmt_underline"), icon: "mdi:format-underline", shortcut: `${mod}U`, checked: !!f?.underline, disabled: !can, run: fmt("underline") },
        {
          id: "fmt-align",
          label: o.t("fmt_align"),
          icon: "mdi:format-align-left",
          disabled: !can,
          run: () => {},
          children: ALIGNS.map(([value, icon, key]) => ({ id: `fmt-align-${value}`, label: o.t(key as never), icon, checked: (f?.align ?? "left") === value, run: fmt("align", value) })),
        },
      );
    }
    return out;
  }

  return { selectAll, copy, cut, paste, items };
}

