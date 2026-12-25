/**
 * The fonts a host brings for documents. They are the page's, not a view's: text is measured and
 * painted outside any view too, by the width caches of a module or by a page shown in a dialog.
 */
import type { DocumentFonts } from "./host";

const waiting = new Set<() => void>();
let installed: { fonts: DocumentFonts; off: () => void } | null = null;

/** The host's fonts, from now on. Without them text is drawn with what the system has. */
export function installDocumentFonts(fonts: DocumentFonts): void {
  installed?.off();
  installed = { fonts, off: fonts.onLoaded(() => [...waiting].forEach((cb) => cb())) };
}

/** The installed fonts; callbacks may be added before there are any. */
export const documentFonts: DocumentFonts = {
  onLoaded(cb) {
    waiting.add(cb);
    return () => void waiting.delete(cb);
  },
  request: (font) => installed?.fonts.request(font),
};
