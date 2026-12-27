/**
 * What the slide view asks of its host. The view lays out nothing and writes nothing itself: the
 * host's engine reads and writes the file, and the host brings its texts, dialogs and settings. A
 * host makes one port for each view, in the view's setup, and gives it to the parts below with
 * `provideSlidePort`.
 *
 * Every read and write goes to the file shown when it starts: the view asks `host()` for each
 * one and keeps none, so a write that waited never lands in the wrong file.
 */
import type { OfficeLocale } from "amba-office-render";
import { inject, provide, type Component, type InjectionKey, type MaybeRefOrGetter, type Ref } from "vue";
import type { ToolbarSetup } from "../tool-tabs";
import type { OfficeViewer } from "../document/viewer";
import type { DocumentClosing, DocumentDialog, DocumentFile, DocumentHostMark, DocumentMenuItem, DocumentPlaceHistory } from "../document/host";
import type {
  NewTextSpec,
  PptxSlideLayout,
  SlideChartData,
  SlideChartKind,
  SlideChartRead,
  SlideEditOp,
  SlideEditResult,
  SlideFormatChange,
  SlideFormatReadout,
  SlideFormatResult,
  SlideLayouts,
  SlideLevelTarget,
  SlideNewTextResult,
  SlideObjectResult,
  SlideRevertResult,
  SlideTableAction,
  SlideTableGrid,
  SlideTextAt,
  SlideTextResult,
} from "./types";

/** The reads of one file. Slides are 1-based except where said. A refusal rejects with a `SlideViewError`. */
export interface SlideReads {
  /** `locale`: the language of the labels of what is drawn as a stand-in (charts, objects). */
  layout(locale?: OfficeLocale): Promise<PptxSlideLayout>;
  /** The first `count` slides of a deck that was not read yet, with `partial` set when there are more;
   * the view then asks for the whole `layout`. Left out: the view waits for that. */
  firstSlides?(count: number, locale?: OfficeLocale): Promise<PptxSlideLayout>;
  /** The display list bytes of 0-based `slide` of `version`. */
  slide(slide: number, version: string, locale?: OfficeLocale): Promise<ArrayBuffer | Uint8Array>;
  /** The deck's layouts and which one each slide has. */
  layouts(): Promise<SlideLayouts>;
  chartData(slide: number, shapeId: number): Promise<SlideChartRead>;
  tableGrid(slide: number, shapeId: number): Promise<SlideTableGrid>;
  /** The format at a caret or over `from..to` (code points) of a paragraph. */
  textFormat(slide: number, shapeId: number, para: number, from: number, to: number, cell?: [number, number] | null): Promise<SlideFormatReadout>;
}

/** The calls that write nothing: all that a viewer may make. */
export const SLIDE_READS: Record<keyof SlideReads, true> = { layout: true, firstSlides: true, slide: true, layouts: true, chartData: true, tableGrid: true, textFormat: true };

/**
 * The writes of one file. Each is based on the version `base` the view has seen, is refused when
 * the file has another one by then, and answers with the version it wrote. Slides are 1-based,
 * `shapeId` is the shape's `cNvPr` id, `para` is 0-based among the shape's paragraphs. A refusal
 * rejects with a `SlideEditError` or a `SlideTextError` and writes nothing.
 */
export interface SlideWrites {
  /** Adds, copies, removes and moves slides, all in one write. */
  editSlides(ops: SlideEditOp[], base: string): Promise<SlideEditResult>;
  /** Puts the file back as it was before the write `revisionId`; a conflict once it was changed since. */
  revert(revisionId: string, base: string): Promise<SlideRevertResult>;
  /** Replaces a paragraph's text: `\n` splits it, U+000B is a line break. */
  editText(slide: number, shapeId: number, para: number, text: string, base: string, at?: SlideTextAt): Promise<SlideTextResult>;
  /** Makes a shape that holds `text`. */
  createText(slide: number, spec: NewTextSpec, text: string, base: string): Promise<SlideNewTextResult>;
  /** Formats `from..to` (code points; equal: the whole paragraph) and the paragraph itself. */
  formatText(slide: number, shapeId: number, para: number, from: number, to: number, change: SlideFormatChange, base: string, cell?: [number, number] | null): Promise<SlideFormatResult>;
  /** Puts paragraphs one level deeper (1) or shallower (-1). */
  shiftLevels(slide: number, targets: SlideLevelTarget[], delta: 1 | -1, base: string): Promise<SlideFormatResult>;
  setNotes(slide: number, text: string, base: string): Promise<SlideObjectResult>;
  changeLayout(slide: number, layout: number, base: string): Promise<SlideObjectResult>;
  /** Moves, resizes and rotates a shape: the frame in EMU, `rot` in 60 000ths of a degree. */
  transformShape(slide: number, shapeId: number, frame: { x: number; y: number; cx: number; cy: number; rot: number }, base: string): Promise<SlideObjectResult>;
  /** Moves a shape in the drawing order of its slide. */
  reorderShape(slide: number, shapeId: number, to: "front" | "back" | "forward" | "backward", base: string): Promise<SlideObjectResult>;
  duplicateShape(slide: number, shapeId: number, base: string): Promise<SlideObjectResult>;
  /** Copies shapes of `fromSlide` onto `slide`; `cut` removes the originals. */
  pasteShapes(slide: number, fromSlide: number, shapeIds: number[], cut: boolean, offset: { dx: number; dy: number } | null, base: string): Promise<SlideObjectResult>;
  deleteShape(slide: number, shapeId: number, base: string): Promise<SlideObjectResult>;
  /** `imagePath`: a path the host's `PicturePicker` or `SlideDrop` gave. */
  insertPicture(slide: number, imagePath: string, base: string): Promise<SlideObjectResult>;
  replaceImage(slide: number, shapeId: number, imagePath: string, base: string): Promise<SlideObjectResult>;
  insertTable(slide: number, rows: number, cols: number, base: string): Promise<SlideObjectResult>;
  /** Adds or removes a row or a column at the 0-based cell (`row`, `col`). */
  editTable(slide: number, shapeId: number, action: SlideTableAction, row: number, col: number, base: string): Promise<SlideObjectResult>;
  insertChart(slide: number, kind: SlideChartKind, data: SlideChartData, base: string): Promise<SlideObjectResult>;
  setChartData(slide: number, shapeId: number, data: SlideChartData, base: string): Promise<SlideObjectResult>;
}

/** The reads and writes of the file shown when the host was asked for them. */
export interface SlideHost extends SlideReads, SlideWrites {}

/** What is dropped on the view; the payload is the host's own. */
export interface SlideDrop {
  /** It carries a picture the slide can take. */
  accepts(payload: unknown): boolean;
  /** Puts its pictures on the slide, one after the other. */
  drop(payload: unknown): Promise<void>;
}

/** A mark of the host's on a slide. Its look is the host's: the class `slide-mark--<kind>`. */
export type SlideHostMark = Omit<DocumentHostMark, "kind"> & { kind: string };

/** What the host's own features see of the view. */
export interface SlideExtrasView<K extends string = string> {
  layout: Ref<PptxSlideLayout | null>;
  /** The slide shown, 0-based. */
  current: Ref<number>;
  root(): HTMLElement | null;
  /** Shows a 0-based slide. */
  go(slide: number): void;
  /** The user types now. */
  userBusy(): boolean;
  /** The file is shown read-only. */
  locked(): boolean;
  /** Shows a warning in the view's bar. */
  notice(key: K): void;
}

/** The host's own features in the view: marks on the slides, menu entries and a shape's history. */
export interface SlideExtras {
  /** Marks on the slide shown. */
  marks: Readonly<Ref<SlideHostMark[]>>;
  /** 0-based slides whose thumbnails have the class `sdv-thumb--flashed`; the look is the host's. */
  flashedSlides: Readonly<Ref<number[]>>;
  /** Entries for a right-click on 0-based `slide`; `shape`: the one under the pointer, `place` what a reference to it says. */
  menuItems(slide: number, shape: { id: number | null; name: string; place: string } | null): DocumentMenuItem[];
  history: DocumentPlaceHistory;
  /** What the host wants to find on the mounted view. */
  exposed?: Record<string, unknown>;
}

/** The settings the view remembers for every file: the notes pane is open, a PDF has the notes. */
export type SlideSetting = "notesOpen" | "pdfNotes";

export interface SlidePort<K extends string = string> {
  file: DocumentFile;
  /** The reads and writes of the file shown now; null without one. */
  host(): SlideHost | null;
  /** A read's error as text. */
  errorText(e: unknown): string;
  /** The read was refused because the file has changed. */
  isStale(e: unknown): boolean;
  /** The host's own phrase for a refusal that starts with a code (`code: …`); null: the view's text. */
  refusalText(message: string): string | null;
  /** The host's texts. */
  t: (key: K, params?: Record<string, string | number>) => string;
  /** The language of the texts; another one draws the deck again. */
  locale(): OfficeLocale;
  /** Whether another writer holds the file now. Call it in setup. */
  useBusy(): { busy: Ref<boolean> };
  closing: DocumentClosing;
  /** Null when nothing is remembered, or it cannot be read. */
  setting: { load(name: SlideSetting): string | null; save(name: SlideSetting, value: string): void };
  /** Clears a shown place on Escape or a click elsewhere, while `active`. Call it in setup. */
  useHighlightDismiss(active: Ref<boolean>, clear: () => void): void;
  dialog: DocumentDialog;
  /** Picks a picture the host can read. Props: `title`; events: `pick` (its path), `close`. Null: the view does not offer one. */
  PicturePicker: Component | null;
  /** The zoom buttons. Props: `prefix`, `percent`, `fit`, `fitLabel`; events: `step`, `fit`. */
  ZoomCluster: Component;
  /** Where the zoom goes when the host shows it outside the view; null: in the view's bar. */
  barEnd: Ref<HTMLElement | null> | null;
  /** Commands the host hides, moves and adds in the toolbar; absent: the editor's own order. */
  toolbar?: MaybeRefOrGetter<ToolbarSetup | undefined>;
  /** The file is only shown, without any bar of the editor: the host drives it with the handle `view`. */
  viewer?: MaybeRefOrGetter<OfficeViewer | undefined>;
  /** Pictures dropped on the view; null when the host brings none. */
  drop: {
    pictures(o: { editable: () => boolean; insert: (path: string) => Promise<boolean>; failed: () => void }): SlideDrop;
    /** Takes drops on `el` while `target` gives one. Call it in setup. */
    useTarget(el: Ref<HTMLElement | null>, target: () => SlideDrop | null): void;
  } | null;
  /** The host's own features. Call it once, in setup. */
  extras(view: SlideExtrasView<K>): SlideExtras;
  /** Classes of the host's own on the place it asked for: on the marks over a quote or a shape, on a whole slide. */
  placeClass?: { mark?: string; page?: string };
  /** Counts what a leak check watches: the layouts and the decoded slides. */
  live?: { layout(l: PptxSlideLayout): void; slide(decoded: object): void };
  /** Asks `bitmaps` how many the view holds when memory is reported; returns what stops it. */
  onMemoryReport?(bitmaps: () => number): () => void;
  /** Shows the mounted view to tests in the running app; returns what hides it again. Development builds only. */
  debug?(view: SlideDebugView): () => void;
}

/** The mounted view as the tests see it. */
export interface SlideDebugView {
  el: HTMLElement | null;
  layout: Ref<PptxSlideLayout | null>;
  [part: string]: unknown;
}

/** A text body on a slide: the shape that holds it (a group's child, a table's frame) and the table cell. */
export interface SlideProbeBody {
  shape: string;
  cell: [number, number] | null;
}

/** A place in a text body: the paragraph in it and code points into its text. */
export interface SlideProbePlace extends SlideProbeBody {
  paragraph: number;
  offset: number;
}

/** A paragraph of a slide. */
export interface SlideProbeParagraph extends SlideProbeBody {
  /** The top-level shape around the text. */
  outer: string;
  /** Its index in the text body; null where the text cannot be edited. */
  paragraph: number | null;
  /** A line break reads as U+000B. */
  text: string;
  /** The boxes of its lines, slide points. */
  lines: Array<{ x: number; y: number; w: number; h: number }>;
}

/** What tests in the running app read of a view, without knowing its parts. Slides are 0-based. */
export interface SlideProbe {
  /** The version of the deck shown; null while none is. */
  version(): string | null;
  slideCount(): number;
  /** The slide shown. */
  current(): number;
  /** The slides whose picture is ready to paint. */
  drawn(): number[];
  paragraphs(slide: number): SlideProbeParagraph[];
  /** The top-level shapes; `place`: what a reference to one says. */
  shapes(slide: number): Array<{ id: string; name: string; element: string; place: string; rect: { x: number; y: number; w: number; h: number } }>;
  /** Client px of the text position on the slide shown; null when it is not there. */
  point(at: SlideProbePlace): { x: number; y: number } | null;
  /** The caret while text is typed. */
  caret(): SlideProbePlace | null;
  /** The selected text of the slide shown, typed or not; null when there is none. */
  selection(): string | null;
}

const KEY: InjectionKey<SlidePort> = Symbol("slidePort");

/** Gives the port to the components below. */
export function provideSlidePort<K extends string>(port: SlidePort<K>): void {
  provide(KEY, port as unknown as SlidePort);
}

/** The view's port; `K`: the host's text keys. */
export function useSlidePort<K extends string = string>(): SlidePort<K> {
  const port = inject(KEY, null);
  if (!port) throw new Error("No slide port is provided.");
  return port as unknown as SlidePort<K>;
}
