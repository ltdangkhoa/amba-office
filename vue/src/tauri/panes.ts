/** Which editor shows a file. Each one is loaded when a file first needs it. */
import type { Component } from "vue";
import type { OfficeFile } from "./openFile";

type Load = () => Promise<{ default: Component }>;

const sheet: Load = () => import("./SheetPane.vue");
const word: Load = () => import("./WordPane.vue");
const slides: Load = () => import("./SlidesPane.vue");
/** The files that are no spreadsheets, by their extension. */
const DOCUMENTS: Record<string, Load> = { docx: word, doc: word, pptx: slides, ppt: slides };

type Format = Pick<OfficeFile, "format">;
export const isDocument = ({ format }: Format): boolean => Object.hasOwn(DOCUMENTS, format);
export const loadPane = async (file: Format): Promise<Component> => (await (isDocument(file) ? DOCUMENTS[file.format] : sheet)()).default;
