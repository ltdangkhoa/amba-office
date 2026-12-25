// A face that is still loading is measured with another family. The browser draws the typed text anew when the face
// comes; the caret behind it has to go along without a key.
import { afterEach, expect, it } from "vitest";
import { computed, effectScope, shallowRef } from "vue";
import { installDocumentFonts } from "../document/fonts";
import { typedDraw } from "./typedDraw";
import type { Measure, PageText } from "./pageText";
import type { Session, TypingCore } from "./typingSession";
import { shownAs } from "./typedDraw";
import { paragraphTexts } from "./wordDoc";
import { fakeDocument } from "./word.testkit";
import { textOnPage } from "./wordLines.testkit";

const scope = effectScope();
afterEach(() => scope.stop());

it("the caret goes along when the face of the typed letters comes", () => {
  let came = () => {};
  installDocumentFonts({ onLoaded: (cb: () => void) => ((came = cb), () => {}) } as unknown as Parameters<typeof installDocumentFonts>[0]);
  let wide = 6;
  const measure = Object.assign((text: string) => Array.from(text).length * wide, { kerned: () => false }) as Measure;
  const doc = fakeDocument([{ text: "Revenue" }]);
  const l = doc.layout;
  const page = textOnPage(l, doc.lists) as PageText;
  const s = { paragraph: 0, saved: "Revenue", text: "Revenueabcd", caret: 11, range: null, links: [], breaks: [], owned: true } as Session;
  const core = {
    o: { layout: shallowRef(l), textOf: () => page, fragmentsOf: (p: number) => l.fragments.filter((f) => f.page === p), measure, caretPosition: () => null, port: {}, lists: shallowRef(new Map([[0, doc.lists[0]]])) },
    ed: { baseVersion: () => l.fileVersion, line: () => 0, saving: shallowRef(false) },
    session: shallowRef(s), composition: shallowRef(""), blocked: new Set(), pending: { split: null, joining: null },
    beforeSplit: () => false, beforeJoin: () => false, shownAt: () => 0, caughtUp: () => false,
    layoutText: (p: number) => paragraphTexts(l).get(p)?.text ?? null, paraFrags: (p: number) => paragraphTexts(l).get(p)?.frags ?? [],
  } as unknown as TypingCore;
  core.shown = (of) => shownAs(core, of);
  const caret = scope.run(() => {
    const draw = typedDraw(core);
    return computed(() => draw.caretFor(0));
  })!;
  const before = caret.value!.x;
  wide = 8;
  expect(caret.value!.x).toBe(before);
  came();
  expect(caret.value!.x).toBeCloseTo(before + 4 * 2, 3);
});
