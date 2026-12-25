/** Which editor shows a file. */
import type { Component } from "vue";
import SheetPane from "../SheetPane.vue";
import SlidesPane from "../SlidesPane.vue";
import WordPane from "../WordPane.vue";
import type { StudioFile } from "./commands";

/** The files that are no spreadsheets, by their extension. */
const DOCUMENTS: Record<string, Component> = { docx: WordPane, pptx: SlidesPane };

type Format = Pick<StudioFile, "format">;
export const isDocument = ({ format }: Format): boolean => Object.hasOwn(DOCUMENTS, format);
export const paneOf = ({ format }: Format): Component => (isDocument({ format }) ? DOCUMENTS[format] : SheetPane);
