/**
 * "Go to a place" targets of the Word page view (split out of WordPagesViewer): `#h=…`, `#"…"`,
 * `#p3`, `#para=12`. Resolves the host's target against the layout, scrolls to it, keeps its
 * highlight (marks, quote, page outline) and reports found / not found once per target.
 */
import { nextTick, ref, shallowRef, watch } from "vue";
import type { WordPort, WordTarget, WordTargetResult } from "./port";
import type { DocxPageLayout } from "./types";
import { quoteOnPage, type PageMark, type PageText } from "./pageText";
import { resolveWordTarget, type WordPlace } from "./wordDoc";

export function useWordTarget(o: {
  port: Pick<WordPort, "useHighlightDismiss">;
  target: () => WordTarget | null | undefined;
  targetKey: () => number | undefined;
  layout: () => DocxPageLayout | null;
  textOf: (page: number) => PageText | null;
  reveal: (page: number, yPt: number) => void;
  goPage: (page: number) => void;
  report: (result: WordTargetResult) => void;
}) {
  const refPlace = shallowRef<WordPlace | null>(null);
  const targetActive = ref(false);
  let lastReport: { target: WordTarget; key: number | undefined; result: WordTargetResult } | null = null;

  function clearTarget() {
    refPlace.value = null;
    targetActive.value = false;
  }
  o.port.useHighlightDismiss(targetActive, clearTarget);

  function report(target: WordTarget, result: WordTargetResult) {
    const key = o.targetKey();
    if (lastReport && lastReport.target === target && lastReport.key === key && lastReport.result === result) return;
    lastReport = { target, key, result };
    o.report(result);
  }

  async function applyTarget() {
    clearTarget();
    const target = o.target();
    const l = o.layout();
    if (!target || !l) return;
    const place = resolveWordTarget(l, target);
    if (place === "unsupported" || !place) return report(target, place ? "unsupported" : "not_found");
    await nextTick();
    if (place.wholePage && !place.marks.length) o.goPage(place.page);
    else o.reveal(place.page, place.y);
    refPlace.value = place;
    targetActive.value = true;
    report(target, place.missing ? "not_found" : "found");
  }

  watch(
    () => [o.target(), o.targetKey(), o.layout()?.fileVersion] as const,
    ([, , v], old) => {
      // A new version of the same file keeps the shown highlight (it is recomputed below).
      if (old && old[0] === o.target() && old[1] === o.targetKey() && v !== old[2]) {
        const target = o.target();
        const l = o.layout();
        if (refPlace.value && target && l) {
          const p = resolveWordTarget(l, target);
          refPlace.value = p && p !== "unsupported" ? p : null;
        }
        return;
      }
      void applyTarget();
    },
  );

  function refMarks(page: number): PageMark[] {
    const place = refPlace.value;
    if (!place) return [];
    if (place.quote && page === place.page) {
      const pt = o.textOf(page);
      const m = pt ? quoteOnPage(pt, place.quote) : null;
      if (m) return m.rects.map((rect) => ({ rect, kind: "ref" }));
    }
    return place.marks.filter((m) => m.page === page).map((m) => ({ rect: m.rect, kind: "ref" }));
  }

  return { refPlace, clearTarget, applyTarget, refMarks };
}
