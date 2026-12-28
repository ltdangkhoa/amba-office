const STAYS_OPEN = "the studio keeps a document open while a text of it is not saved";
const NO_BIG_XLS = "the big .xls file of this scenario is not written here yet";
const NO_DOCUMENT_PDF = "the studio writes no PDF of a document or a deck";
/**
 * What the studio cannot do of the shared scenarios: the step, and why. The report shows each as
 * skipped with this reason. A line goes away when the studio has the tool.
 */
export const DIFFERENCES: Readonly<Record<string, string>> = {
  "ak-close": STAYS_OPEN,
  "ak-close-click": STAYS_OPEN,
  "pk-5": STAYS_OPEN,
  "pn-5": STAYS_OPEN,
  "wk-6": STAYS_OPEN,
  "xk-5": STAYS_OPEN,
  "xn-5": STAYS_OPEN,
  "big-big-xls": NO_BIG_XLS,
  "mem-big-xls": NO_BIG_XLS,
  "mem-pdf": NO_DOCUMENT_PDF,
  "fc-4": STAYS_OPEN,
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
  "w-type-widths": "it needs the measure of typed letters, which the document editor keeps to itself",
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
