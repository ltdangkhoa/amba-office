/** Every Vietnamese text of the editors. Those of the shared parts are in the main entry. */
import type { OfficeTexts } from "../words";
import { editor } from "./editor.vi";
import { sheet } from "./sheet.vi";
import { slides } from "./slides.vi";
import { word } from "./word.vi";

export const texts: OfficeTexts = { editor, sheet, word, slides };
