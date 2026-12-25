import type { DocxParagraphEditError } from "./types";

/** The host starts a refusal of an edit a `.doc` cannot save with its code (`doc_table_unsupported: …`). */
export const isDocRefusal = (err: { message?: string; detail?: string }) => /\bdoc_[a-z_]+_unsupported\b/.test(`${err.message ?? ""} ${err.detail ?? ""}`);

export function errorOf(e: unknown): DocxParagraphEditError {
  if (e && typeof e === "object" && "kind" in e) return e as DocxParagraphEditError;
  return { kind: "failed", message: e instanceof Error ? e.message : String(e) };
}
