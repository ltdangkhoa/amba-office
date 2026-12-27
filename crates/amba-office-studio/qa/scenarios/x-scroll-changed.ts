/** The package's scenario in the studio: the other writer uses the plugin's own commands. */
import { sheetScrollChanged } from "amba-office-qa/scenarios/x-scroll-changed";
import { notice } from "amba-office-qa/xls";
import { language } from "../../src/i18n";
import { cellWriter, keptNotice } from "../others";

export default sheetScrollChanged(cellWriter, () => notice() ?? keptNotice(), () => language.value);
