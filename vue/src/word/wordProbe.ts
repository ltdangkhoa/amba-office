/**
 * What the tests in the running app read of a Word page view (`WordProbe`): where a character is
 * on the screen, the lines of a page, the caret, the selection, the paragraphs and the refusals.
 * Development builds only: `scripts/visual/check-dist-no-mock.mjs` looks for the marker below in
 * the built app and fails when it finds it.
 */
import type { DocxFragmentInfo, DocxPageLayout } from "./types";
import type { WordProbe, WordProbeEnd } from "./port";
import type { Ref } from "vue";
import type { DocCaret } from "./caretNav";
import { lineParagraph, type PageText, type TextLine } from "./pageText";
import { caretToOffset } from "./paraOffset";
import { wordRefusals } from "./refusalLog";
import { caretOfOffset } from "./useWordEditView";
import { paragraphTexts } from "./wordDoc";

export const WORD_PROBE_MARKER = "word-probe:development-only";

/** The parts of the mounted view the probe reads. */
export interface ProbeView {
  el: HTMLElement | null;
  layout: Ref<DocxPageLayout | null>;
  textOf: (page: number) => PageText | null;
  fragmentsOf: (page: number) => DocxFragmentInfo[];
  scale: Ref<number>;
  selection: { range: Ref<[DocCaret, DocCaret] | null> };
  caret: { position: () => { paragraph: number | null; offset: number | null } | null };
  typing: { session: Ref<{ paragraph: number; caret: number; owned: boolean } | null> };
}

export function wordProbe(v: ProbeView): WordProbe & { marker: string } {
  /** The x of the caret before character `index` of a line, a little inside the character. In text from right to
   * left the character is at the left of its place. */
  function xAt(line: TextLine, index: number): number {
    const { chars, laid } = line;
    if (!chars.length) return (line.box?.x0 ?? 72) + 1;
    if (index >= chars.length) return (laid ? laid.xs[laid.xs.length - 1] : chars[chars.length - 1].x1) + 1;
    const { x0, x1 } = chars[index];
    const x = laid?.xs[index] ?? x0;
    const inside = Math.min(1, (x1 - x0) / 4);
    return x === x0 ? x0 + inside : x === x1 ? x1 - inside : x;
  }
  const end = (c: DocCaret): WordProbeEnd | null => {
    const at = caretToOffset(v.textOf(c.page), c, v.fragmentsOf(c.page));
    return at && { paragraph: at.paragraph, offset: at.offset, page: c.page, line: c.line };
  };
  return {
    marker: WORD_PROBE_MARKER,
    paragraphs() {
      const l = v.layout.value;
      return new Map(l ? [...paragraphTexts(l)].map(([i, p]) => [i, p.text]) : []);
    },
    lines(page) {
      const pt = v.textOf(page);
      if (!pt) return null;
      const frags = v.fragmentsOf(page);
      return pt.lines.map((l) => {
        const last = l.chars[l.chars.length - 1];
        return { paragraph: lineParagraph(l, frags), label: l.label?.text ?? "", labelBox: l.label ? { x0: l.label.x0, x1: l.label.x1 } : null, text: l.chars.map((c) => c.ch).join(""), x0: l.chars[0]?.x0 ?? l.box?.x0 ?? 0, x1: last?.x1 ?? l.box?.x0 ?? 0, top: l.top, bottom: l.bottom, chars: l.chars.map(({ ch, x0, x1 }) => ({ ch, x0, x1 })) };
      });
    },
    point(paragraph, offset) {
      const l = v.layout.value;
      const c = l ? caretOfOffset(l, paragraph, offset, v.textOf, v.fragmentsOf) : null;
      if (!c || c === "missing") return null;
      const line = v.textOf(c.page)?.lines[c.line];
      const box = v.el?.querySelector<HTMLElement>(`.wpv-page[data-page="${c.page}"]`)?.getBoundingClientRect();
      if (!line || !box) return null;
      const s = v.scale.value;
      return { page: c.page, x: box.left + xAt(line, c.index) * s, y: box.top + ((line.top + line.bottom) / 2) * s };
    },
    caret() {
      const typed = v.typing.session.value;
      if (typed?.owned) return { paragraph: typed.paragraph, offset: typed.caret };
      const at = v.caret.position();
      return at && at.paragraph !== null && at.offset !== null ? { paragraph: at.paragraph, offset: at.offset } : null;
    },
    selection() {
      const [from, to] = v.selection.range.value?.map(end) ?? [];
      return from && to ? { from, to } : null;
    },
    refusals: wordRefusals,
  };
}
