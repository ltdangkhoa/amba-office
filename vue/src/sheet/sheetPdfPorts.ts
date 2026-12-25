/**
 * What the PDF dialog asks of its host: how a print job falls into pages, one page of it to look at,
 * the export itself, and the page setup written into the file. Sizes are in points, margins in inches.
 */
import type { OfficeLocale } from "amba-office-render";

/** Which sheets to print. */
export type SheetPdfSheets = { kind: "all" } | { kind: "named"; names: string[] };

/** The choices of the dialog that replace the file's page setup. What is absent stays as in the file. */
export interface SheetPrintOverrides {
  orientation?: "portrait" | "landscape";
  /** Paper code of the file format: 1 Letter, 8 A3, 9 A4. */
  paperSize?: number;
  /** Fixed scale in percent (10 to 400); turns fitting off. */
  scale?: number;
  /** Pages wide (0: as many as needed); turns fitting on. */
  fitToWidth?: number;
  /** Pages tall (0: as many as needed); turns fitting on. */
  fitToHeight?: number;
  /** `A1:H40`; "" prints the used range. */
  printArea?: string;
  /** Rows repeated on every page (`1:3`); "" for none. */
  titleRows?: string;
  gridLines?: boolean;
  headings?: boolean;
  /** Left, right, top, bottom, header, footer. */
  margins?: [number, number, number, number, number, number];
}

/** The page setup of a sheet, with the overrides applied. */
export interface SheetPageSetup {
  paperSize: number | null;
  orientation: "portrait" | "landscape";
  scale: number;
  fitToPage: boolean;
  fitToWidth: number;
  fitToHeight: number;
  margins: { left: number; right: number; top: number; bottom: number; header: number; footer: number };
  gridLines: boolean;
  headings: boolean;
}

/** How one sheet of a job prints. */
export interface SheetPrintSheet {
  name: string;
  pages: number;
  width: number;
  height: number;
  setup: SheetPageSetup;
  /** The printed areas (`A1:H40`, comma separated). */
  printArea: string;
  /** Repeated rows (`1:3`) or "". */
  titleRows: string;
}

export interface SheetPrintLayout {
  /** Pages of the whole job. */
  total: number;
  sheets: SheetPrintSheet[];
}

/** The calls of the PDF dialog. The first three show the tool, the last one its "save to file". */
export interface SheetPdfCalls {
  /** Pages and page sizes of a job (reads only). */
  printLayout(sheets: SheetPdfSheets, overrides: SheetPrintOverrides | undefined, locale: OfficeLocale): Promise<SheetPrintLayout>;
  /** Page `page` of the job, from 0, as a display list (reads only). */
  printPage(sheets: SheetPdfSheets, overrides: SheetPrintOverrides, locale: OfficeLocale, page: number): Promise<ArrayBuffer | Uint8Array>;
  /**
   * Writes the PDF where the host decides; the workbook stays as it is. `path` is what the host's
   * `onExported` gets. Null: the person gave up (a save dialog), and the dialog stays open.
   */
  exportPdf(sheets: SheetPdfSheets, overrides: SheetPrintOverrides, locale: OfficeLocale): Promise<SheetPdfFile | null>;
  /** Writes the page setup of `sheets` into the file as one owner edit. */
  savePageSetup(sheets: string[], overrides: SheetPrintOverrides, baseVersion: string): Promise<{ fileVersion: string; revisionId: string | null }>;
}

/** The PDF the host wrote. */
export interface SheetPdfFile {
  path: string | null;
  /** Scripts drawn as empty boxes, because no font covers them. */
  missingScripts?: string[];
}
