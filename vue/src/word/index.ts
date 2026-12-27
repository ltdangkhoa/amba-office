/** The view: a host makes its port, gives it with `provideWordPort` and shows this below it. */
export { default as WordEditor } from "./WordEditor.vue";
export { wordMessages, wordText, type WordMessages, type WordTextKey } from "./wordMessages";
/** The boxes of a page's paragraphs, for the marks a host draws on them (`WordExtras.marksFor`). */
export { fragmentsOnPage } from "./wordDoc";
/** The pause after which typing begins a new undo step, ms, for a host that groups its own versions alike. */
export { BURST_PAUSE_MS } from "./typingBurst";
export { wordProbe, type ProbeView } from "./wordProbe";
export { installWordFonts, provideWordPort, useWordPort, wordFonts } from "./port";
export type {
  WordAnswer,
  WordAnswerPlace,
  WordArea,
  WordClosing,
  WordCommentBox,
  WordDebugView,
  WordExtras,
  WordExtrasView,
  WordFile,
  WordFonts,
  WordHost,
  WordHostMark,
  WordMenuItem,
  WordMenuRequest,
  WordOwedText,
  WordPlaceRef,
  WordPort,
  WordProbe,
  WordProbeEnd,
  WordProbeLine,
  WordProbePlace,
  WordReads,
  WordSetting,
  WordUnsent,
  WordStep,
  WordTarget,
  WordTargetResult,
  WordTypedAsk,
  WordTypedPlace,
  WordTypedRange,
  WordWrites,
} from "./port";
export type * from "./types";
export type { OfficeView, OfficeViewer, OfficeViewFind, OfficeViewParts, OfficeViewZoom } from "../document/viewer";
