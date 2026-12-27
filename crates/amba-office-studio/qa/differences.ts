const STAYS_OPEN = "the studio keeps a document open while a text of it is not saved";
const NO_DOC = "the studio opens .docx documents only, no .doc";
const NO_PPT = "the studio opens .pptx decks only, no .ppt";
const NO_PICTURE = "the studio has no way to choose a picture file";
const NO_DOCUMENT_PDF = "the studio writes no PDF of a document or a deck";
const LONG = "a long or a speed run of the editors, not registered here yet";
/** Every step of a scenario, `id-1` to `id-count`. */
function skipped(id: string, count: number, why: string): Record<string, string> {
  return Object.fromEntries(Array.from({ length: count }, (_, i) => [`${id}-${i + 1}`, why]));
}

/**
 * What the studio cannot do of the shared scenarios: the step, and why. The report shows each as
 * skipped with this reason. A line goes away when the studio has the tool.
 */
export const DIFFERENCES: Readonly<Record<string, string>> = {
  ...skipped("wde", 14, NO_DOC),
  ...skipped("wdt", 9, NO_DOC),
  ...skipped("w-doc", 9, NO_DOC),
  "w-doc-16": NO_DOC,
  "ak-close": STAYS_OPEN,
  "ak-close-click": STAYS_OPEN,
  "pk-5": STAYS_OPEN,
  "pn-5": STAYS_OPEN,
  "wk-6": STAYS_OPEN,
  "xk-5": STAYS_OPEN,
  "xn-5": STAYS_OPEN,
  "bin9-7": NO_DOC,
  "bin9-8": NO_PPT,
  "bin10-1": NO_PPT,
  "bin10-2": NO_PPT,
  "m-ppt": NO_PPT,
  "m-doc": NO_DOC,
  "m-keep": "it compares a .ppt and a .doc too, which the studio does not open",
  "fc-4": STAYS_OPEN,
  "fc-6": NO_PICTURE,
  "p3c-3": NO_PICTURE,
  "pdr-5": NO_PICTURE,
  "pdr-16": "it looks for the picture that pdr-5 put in",
  "wp-5": NO_PICTURE,
  "w3hc-3": NO_PICTURE,
  "p3ph-2": NO_DOCUMENT_PDF,
  "wcm-5": "the studio's menu of a comment names no place for an assistant; w-comment-delete deletes one",
  "x-pdf-1": "the studio has no file header with a menu: its PDF button is in the bar, and the other steps press it",
  "x-toolbar-1": "the studio has no file header with a menu and a PDF export",
  "x-xlsb-open-3": "the studio has no written references to the cells of a file",
};

/** The shared scenarios the studio leaves out as a whole, and why. */
export const LEFT_OUT: Readonly<Record<string, string>> = {
  "cjk-pdf": NO_DOCUMENT_PDF,
  "markdown-pdf": "the studio opens no Markdown files",
  "slides-pdf": NO_DOCUMENT_PDF,
  "office-file-lock": "the studio has no folder whose files are locked, and no file header with a lock",
  "p-arrange": `${NO_PICTURE}, and every step works on the one that the first puts in`,
  "p-insert": `${NO_PICTURE}, and every step works on the one that the first puts in`,
  "p-ppt-edit-save": NO_PPT,
  "p-ppt-open": NO_PPT,
  "w-doc-notes-comments": NO_DOC,
  "w-doc-pictures": NO_DOC,
  "w-doc-pictures-fields": NO_DOC,
  "w-doc-structure": NO_DOC,
  "w3-image": `${NO_PICTURE}, and every step works on the one that the first puts in`,
  "w-type-widths": "it needs the measure of typed letters, which the document editor keeps to itself",
  "office-big": LONG,
  "office-mem": LONG,
  "p-edit-sweep": LONG,
  "slides-perf": LONG,
  "w-hunt3-perf": LONG,
  "w-hunt3-soak": LONG,
  "w3-edit-sweep": LONG,
  "w3-type-sweep": LONG,
  "word-perf": LONG,
};

/** Skipped too when the run is not given a program that converts workbooks (`STUDIO_QA_CONVERTER`). */
const NO_CONVERTER = "a second reader needs a program that converts workbooks: give its path in STUDIO_QA_CONVERTER";
export const WITHOUT_CONVERTER: Readonly<Record<string, string>> = {
  "x-bctc-16": NO_CONVERTER,
  "x-pivot-create-7": NO_CONVERTER,
  "x-pivot-refresh-3": NO_CONVERTER,
  "x-xlsb-edit-6": NO_CONVERTER,
  "x-xlsb-rich-8": NO_CONVERTER,
  "x-xlsb-structure-6": NO_CONVERTER,
};

/** Skipped too when there is no pdf.js next to the studio. */
const NO_PDF_READER = "the written PDF is read with pdf.js, which is not installed here";
export const WITHOUT_PDF_READER: Readonly<Record<string, string>> = Object.fromEntries(
  ["x-pdf-2", "x-pdf-3", "x-pdf-5", "x-pdf-7", "x-pdf-11", "x-pdf-12", "x-pdf-13", "x-pdf-8", "x-pdf-text-4", "x-pdf-text-5", "x-pdf-text-8", "unc-5"].map((id) => [id, NO_PDF_READER]),
);
