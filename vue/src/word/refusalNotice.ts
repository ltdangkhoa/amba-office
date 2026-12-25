import type { WordTextKey } from "./wordMessages";

/** Refusals with their own notice (`word_edit_refused_<reason>`). */
const REFUSALS = new Set(["field", "note", "tracked", "control", "link", "object", "text", "section"]);
/** Table refusals carry the [?] tip saying which tables the editor handles. */
const TABLE_REFUSALS: Record<string, WordTextKey> = {
  nestedTable: "word_edit_refused_nestedTable",
  trackedRow: "word_edit_refused_trackedRow",
  cutsMerge: "word_edit_refused_cutsMerge",
  tableShape: "word_edit_refused_tableShape",
};
/** Table of contents refusals; anything else reads as `unsupported`. */
const TOC_REFUSALS: Record<string, WordTextKey> = {
  tracked: "word_toc_refused_tracked",
  control: "word_toc_refused_control",
  notFound: "word_toc_refused_notFound",
  unsupported: "word_toc_refused_unsupported",
};

export interface RefusalNotice {
  text: WordTextKey;
  tip?: WordTextKey;
  /** Keeps the viewer's "save a .docx copy" in view (a `.doc` refusal). */
  doc?: boolean;
}

/** The notice a refused write shows (`join`: typing joined two paragraphs; `doc`: the file is a `.doc`). */
export function refusalNotice(reason: string, join: boolean, doc: boolean): RefusalNotice {
  if (reason === "noList") return { text: "word_edit_refused_noList" };
  if (reason === "sharedNote") return { text: "word_edit_refused_sharedNote" };
  if (reason === "trackedInside") return { text: "word_edit_refused_trackedInside", tip: "word_edit_tracked_tip" };
  if (join && reason === "unsupported") return { text: "word_type_join_refused" };
  if (TABLE_REFUSALS[reason]) return { text: TABLE_REFUSALS[reason], tip: "wtbl_refused_tip" };
  if (REFUSALS.has(reason)) return { text: `word_edit_refused_${reason}` as WordTextKey };
  if (doc) return { text: "word_edit_refused_unsupported", tip: "word_legacy_tip", doc: true };
  return { text: "word_edit_refused_unsupported" };
}

/** The notice a refused table of contents update or insert shows. */
export const tocRefusalNotice = (reason: string): WordTextKey => TOC_REFUSALS[reason] ?? TOC_REFUSALS.unsupported;
