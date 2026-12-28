/** "Export PDF" of a document or a deck: what is typed is written first, for the PDF is made of the file. */
import { ref } from "vue";
import type { Office } from "./office";

export interface SavedPdf {
  name: string;
  /** The scripts no font of the app covers. */
  missingScripts: string[];
}

/** `make` answers null when the person cancelled the save dialog. */
export function useDocumentPdf<A extends unknown[]>({ file, say, sayError, allWritten }: Office, make: (...args: A) => Promise<SavedPdf | null>) {
  const exporting = ref(false);
  async function run(...args: A) {
    if (exporting.value) return;
    exporting.value = true;
    try {
      const pdf = (await allWritten()) && (await make(...args));
      if (!pdf) return;
      const { name, missingScripts: missing } = pdf;
      if (missing.length) say("pdf_missing_fonts", { name, scripts: missing.join(", ") }, true);
      else say("pdf_saved", { name });
    } catch (e) {
      sayError(e);
    } finally {
      exporting.value = false;
    }
  }
  return { offered: !file.leftOut?.includes("pdf"), exporting, run };
}
