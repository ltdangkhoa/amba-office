/** The view: a host makes its port, gives it with `provideSlidePort` and shows this below it. */
export { default as SlideEditor } from "./SlideEditor.vue";
export { slideMessages, slideText, type SlideMessages, type SlideTextKey } from "./slideMessages";
/** The shapes of a slide and the name a place has for one, for the marks a host draws (`SlideExtras.marks`). */
export { shapeKey, shapesOf } from "./slideSelection";
export type { SlideMark } from "./SlideCanvas.vue";
export { slideProbe, type ProbeView } from "./slideProbe";
export { provideSlidePort, useSlidePort } from "./port";
export { documentFonts, installDocumentFonts } from "../document/fonts";
export { slideEditErrorOf, slideTextErrorOf } from "./errors";
export type {
  SlideDebugView,
  SlideDrop,
  SlideExtras,
  SlideExtrasView,
  SlideHost,
  SlideHostMark,
  SlidePort,
  SlideProbe,
  SlideProbeBody,
  SlideProbeParagraph,
  SlideProbePlace,
  SlideReads,
  SlideSetting,
  SlideWrites,
} from "./port";
export type {
  DocumentClosing,
  DocumentDialog,
  DocumentFile,
  DocumentFonts,
  DocumentHostMark,
  DocumentMenuItem,
  DocumentMenuRequest,
  DocumentPlaceHistory,
  DocumentTarget,
  DocumentTargetResult,
  OwedText,
} from "../document/host";
export type * from "./types";
export type { OfficeView, OfficeViewer, OfficeViewFind, OfficeViewParts, OfficeViewZoom } from "../document/viewer";
