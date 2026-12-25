/**
 * Reads a PDF the studio wrote with pdf.js. The studio has no reader of its own: `qa/run.mjs` gives the
 * folder of one, and the QA page server hands it out.
 */
import type { QaPdf } from "amba-office-qa/host";

declare const __QA_PDF_READER__: string | null;

export const hasPdfReader = () => __QA_PDF_READER__ !== null;

interface Reader {
  GlobalWorkerOptions: { workerSrc: string };
  getDocument(o: Record<string, unknown>): { promise: Promise<Pdf>; destroy(): Promise<void> };
}
interface Pdf {
  numPages: number;
  getPage(n: number): Promise<{ view: number[]; getTextContent(): Promise<{ items: Array<{ str?: string }> }> }>;
}

export async function pdfInfo(bytes: Uint8Array): Promise<QaPdf> {
  if (__QA_PDF_READER__ === null) throw new Error("no PDF reader was given");
  const at = (path: string) => new URL(`${__QA_PDF_READER__}/${path}`, location.href).href;
  const lib = (await import(/* @vite-ignore */ at("legacy/build/pdf.mjs"))) as Reader;
  lib.GlobalWorkerOptions.workerSrc = at("legacy/build/pdf.worker.min.mjs");
  const task = lib.getDocument({ data: bytes.slice(), cMapUrl: at("cmaps/"), cMapPacked: true, standardFontDataUrl: at("standard_fonts/"), wasmUrl: at("wasm/"), iccUrl: at("iccs/"), enableXfa: false });
  try {
    const doc = await task.promise;
    const info: QaPdf = { pages: doc.numPages, sizes: [], text: [] };
    for (let n = 1; n <= doc.numPages; n++) {
      const page = await doc.getPage(n);
      const [x0, y0, x1, y1] = page.view;
      info.sizes.push([Math.abs(x1 - x0), Math.abs(y1 - y0)]);
      const { items } = await page.getTextContent();
      info.text.push(items.map((i) => i.str ?? "").join(" ").normalize("NFC"));
    }
    return info;
  } finally {
    await task.destroy();
  }
}
