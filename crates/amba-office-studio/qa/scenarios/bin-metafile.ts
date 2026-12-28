/** The package's scenario in the studio, for the workbook. */
import { NUMBERS_EN_US } from "amba-office-render";
import { metafiles } from "amba-office-qa/scenarios/bin-metafile";
import { deckCommands } from "amba-office-vue/tauri/internal";
import { idOf } from "../host";

export default metafiles(async (f, slide, fileVersion, locale) => deckCommands.slide(await idOf(f.path), slide, fileVersion, { language: locale, numbers: NUMBERS_EN_US }));
