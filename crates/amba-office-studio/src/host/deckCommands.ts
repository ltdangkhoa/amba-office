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
} from "amba-office-vue/slides";
import { invoke } from "./invoke";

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
  layout: (id: string, locale?: OfficeLocale) => invoke<PptxSlideLayout>("studio_deck_layout", { id, locale }),
  slide: (id: string, slide: number, version: string, locale?: OfficeLocale) => invoke<ArrayBuffer>("studio_deck_slide", { id, slide, version, locale }),
  layouts: (id: string) => invoke<SlideLayouts>("studio_deck_layouts", { id }),
  chart: (id: string, slide: number, shapeId: number) => invoke<SlideChartRead>("studio_deck_chart", { id, slide, shapeId }),
  table: (id: string, slide: number, shapeId: number) => invoke<SlideTableGrid>("studio_deck_table", { id, slide, shapeId }),
  format: (id: string, at: DeckParagraph, from: number, to: number) => invoke<SlideFormatReadout>("studio_deck_format", { id, at, from, to }),
  edit: <T extends object = object>(id: string, edit: DeckEdit, base: string) => invoke<DeckWritten & T>("studio_deck_edit", { id, edit, base }),
  /** `shapeId`: the picture it takes the place of. */
  insertPicture: (id: string, slide: number, shapeId: number | null, bytes: Uint8Array, base: string) =>
    invoke<DeckWritten & { shapeId: number | null }>("studio_deck_insert_picture", { id, slide, shapeId, bytes: Array.from(bytes), base }),
};
