/** What the tests in a running app look into. An app leaves it out. */
import type { GridChart, SheetTab } from "amba-office-render";
import type { SheetGridPort } from "../sheet/sheetPorts";
import type { SheetShell } from "../sheet/useSheetShell";
import type { SlidePort } from "../slides/port";
import type { WordPort } from "../word/port";
import type { OfficeFile } from "./openFile";

export interface OfficeDebug {
  /** Shows the mounted grid of `shell` and its selected `drawing` to the tests; returns what hides it again. */
  grid?(shell: SheetShell<SheetTab>, drawing: () => GridChart | null): () => void;
  word?: WordPort["debug"];
  slides?: SlidePort["debug"];
  /** The recorder of the speed tests. */
  gridPerf?(file: OfficeFile): SheetGridPort["perf"];
  /** Whether a test holds the file: its editor is then read-only, as in an app where others write too. */
  held?(id: string): boolean;
}
