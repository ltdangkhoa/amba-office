/**
 * What is done with a whole workbook: the PDF, cleaning it, and saying once that a save made a
 * damaged file whole.
 */
import type { SheetTab } from "amba-office-render";
import { useSheetPdfExport, useSheetTidy, type SheetFileInfo, type SheetPdfExportOptions, type SheetShell, type SheetTidyOptions } from "../sheet";
import { onBeforeUnmount, watch } from "vue";
import { commands, onOffice } from "./commands";
import type { Office } from "./office";
import { sheetWords } from "./sheetWords";

type Place = SheetTidyOptions & Omit<SheetPdfExportOptions, "onExported" | "errorText"> & { file: SheetFileInfo };

/** `place`: what every tool of the editor is given. */
export function useFileTools(office: Office, shell: SheetShell<SheetTab>, place: Place) {
  const { say } = office;
  const sheetT = sheetWords(office);
  const pdf = useSheetPdfExport({
    ...place,
    onExported: (name, missing) => (missing.length ? say("pdf_missing_fonts", { name, scripts: missing.join(", ") }, true) : say("pdf_saved", { name })),
  });

  const tidy = useSheetTidy(place);
  const heard = onOffice("amba-office://tidy", ({ id, phase }) => id === place.file.key() && tidy.progress(phase));
  onBeforeUnmount(() => void heard.then((stop) => stop()));

  // A damaged .xls is read all the same, and a save writes it anew.
  watch(
    () => shell.grid.layout.value?.fileVersion,
    async (now, before) => {
      if (!now || !before || place.file.binaryExt() !== ".xls") return;
      if (await commands.repaired(place.file.key()).catch(() => false)) say("file_repaired", { name: place.file.name() }, false, "file_repaired_tip");
    },
  );

  const menuItems = () => [...pdf.menuItems(sheetT), ...tidy.menuItems(sheetT)];
  return { pdf, tidy, menuItems };
}
