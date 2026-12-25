/**
 * What the tests in the running app read of a slide view (`SlideProbe`): the paragraphs and shapes
 * of a slide, the slides drawn, where a character is on the screen, the caret and the selection.
 * Development builds only: `scripts/visual/check-dist-no-mock.mjs` looks for the marker below in
 * the built app and fails when it finds it.
 */
import type { PptxSlideLayout } from "./types";
import type { SlideProbe } from "./port";
import type { Ref } from "vue";
import { shapeKey, shapesOf } from "./slideSelection";
import { paragraphsOf } from "./slideText";
import { caretRect, sameBody } from "./slideTyping";

export const SLIDE_PROBE_MARKER = "slide-probe:development-only";

/** The parts of the mounted view the probe reads. */
export interface ProbeView {
  el: HTMLElement | null;
  layout: Ref<PptxSlideLayout | null>;
  lists: Ref<Map<number, unknown>>;
  current: Ref<number>;
  scale: Ref<number>;
  selection: { text: Ref<string> };
  typing: { session: Ref<{ shape: number; cell: [number, number] | null; para: number; text: string; from: number; to: number } | null> };
}

export function slideProbe(v: ProbeView): SlideProbe & { marker: string } {
  const paragraphs = (slide: number) => (v.layout.value ? paragraphsOf(v.layout.value).filter((p) => p.slide === slide) : []);
  return {
    marker: SLIDE_PROBE_MARKER,
    version: () => v.layout.value?.fileVersion ?? null,
    slideCount: () => v.layout.value?.slideCount ?? 0,
    current: () => v.current.value,
    drawn: () => [...v.lists.value.keys()].sort((a, b) => a - b),
    paragraphs: (slide) =>
      paragraphs(slide).map((p) => ({ shape: p.editShape, cell: p.cell, outer: p.shape, paragraph: p.shapePara, text: p.chars.join(""), lines: p.lines.map((l) => ({ ...l.rect })) })),
    shapes(slide) {
      const l = v.layout.value;
      return l ? shapesOf(l, slide).map((s) => ({ id: s.id, name: s.name, element: s.element ?? "", place: shapeKey(l, slide, s), rect: { ...s.rect } })) : [];
    },
    point(at) {
      const p = paragraphs(v.current.value).find((x) => x.shapePara === at.paragraph && sameBody(x, Number(at.shape), at.cell));
      const box = v.el?.querySelector<HTMLElement>("[data-testid='slides-main']")?.getBoundingClientRect();
      if (!p || !box || at.offset < 0 || at.offset > p.chars.length) return null;
      const c = caretRect(p, at.offset);
      const s = v.scale.value;
      // A little inside the character, so that a click there lands on it.
      return { x: box.left + (c.x + 1) * s, y: box.top + (c.y + c.h / 2) * s };
    },
    caret() {
      const t = v.typing.session.value;
      return t ? { shape: String(t.shape), cell: t.cell, paragraph: t.para, offset: t.to } : null;
    },
    selection() {
      const t = v.typing.session.value;
      const text = t ? Array.from(t.text).slice(t.from, t.to).join("") : v.selection.text.value;
      return text || null;
    },
  };
}
