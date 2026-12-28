/** The commands for a deck. Slides count from 1, but from 0 in `layout` and `slide`. */
import type { OfficeLocale } from "amba-office-render";
import type {
  NewTextSpec,
  PptxSlideLayout,
  SlideChartData,
  SlideChartKind,
  SlideChartRead,
  SlideEditOp,
  SlideFormatChange,
  SlideFormatReadout,
  SlideLayouts,
  SlideLevelTarget,
  SlideTableAction,
  SlideTableGrid,
} from "../slides";
import type { SavedPdf } from "./documentPdf";
import { office } from "./invoke";

/** A paragraph: in a shape, or in a cell of a table. */
export interface DeckParagraph {
  slide: number;
  shapeId: number;
  cell: [number, number] | null;
  para: number;
}
export interface DeckShape {
  slide: number;
  shapeId: number;
}

/** One change of a deck. */
export type DeckEdit =
  | { kind: "slides"; ops: SlideEditOp[] }
  | { kind: "text"; at: DeckParagraph; text: string }
  | { kind: "join"; at: DeckParagraph }
  | { kind: "newText"; slide: number; spec: NewTextSpec; text: string }
  | { kind: "format"; at: DeckParagraph; from: number; to: number; change: SlideFormatChange }
  | { kind: "levels"; slide: number; targets: SlideLevelTarget[]; delta: 1 | -1 }
  | { kind: "notes"; slide: number; text: string }
  | { kind: "layout"; slide: number; layout: number }
  | { kind: "transform"; shape: DeckShape; frame: { x: number; y: number; cx: number; cy: number; rot: number } }
  | { kind: "reorder"; shape: DeckShape; to: "front" | "back" | "forward" | "backward" }
  | { kind: "duplicate"; shape: DeckShape }
  | { kind: "delete"; shape: DeckShape }
  | { kind: "paste"; slide: number; fromSlide: number; shapeIds: number[]; cut: boolean; offset: { dx: number; dy: number } | null }
  | { kind: "insertTable"; slide: number; rows: number; cols: number }
  | { kind: "editTable"; shape: DeckShape; action: SlideTableAction; row: number; col: number }
  | { kind: "insertChart"; slide: number; chart: SlideChartKind; data: SlideChartData }
  | { kind: "chartData"; shape: DeckShape; data: SlideChartData };

/** What every write answers; an edit adds what it says of itself. */
export interface DeckWritten {
  fileVersion: string;
  revisionId: string | null;
}

export const deckCommands = {
  layout: (id: string, locale?: OfficeLocale) => office<PptxSlideLayout>("deck_layout", { id, locale }),
  /** Only the first `first` slides of a deck that is not read yet. */
  firstSlides: (id: string, first: number, locale?: OfficeLocale) => office<PptxSlideLayout>("deck_layout", { id, locale, first }),
  slide: (id: string, slide: number, version: string, locale?: OfficeLocale) => office<ArrayBuffer>("deck_slide", { id, slide, version, locale }),
  layouts: (id: string) => office<SlideLayouts>("deck_layouts", { id }),
  chart: (id: string, slide: number, shapeId: number) => office<SlideChartRead>("deck_chart", { id, slide, shapeId }),
  table: (id: string, slide: number, shapeId: number) => office<SlideTableGrid>("deck_table", { id, slide, shapeId }),
  format: (id: string, at: DeckParagraph, from: number, to: number) => office<SlideFormatReadout>("deck_format", { id, at, from, to }),
  /** `notes`: a page for the notes of each slide. Hidden slides are left out. Null when the person cancelled the save dialog. */
  exportPdf: (id: string, notes: boolean, locale: OfficeLocale) => office<SavedPdf | null>("deck_export_pdf", { id, job: { notes, slides: null, includeHidden: false }, locale }),
  edit: <T extends object = object>(id: string, edit: DeckEdit, base: string) => office<DeckWritten & T>("deck_edit", { id, edit, base }),
  /** `shapeId`: the picture it takes the place of. */
  insertPicture: (id: string, slide: number, shapeId: number | null, bytes: Uint8Array, base: string) =>
    office<DeckWritten & { shapeId: number | null }>("deck_insert_picture", { id, slide, shapeId, bytes: Array.from(bytes), base }),
};
