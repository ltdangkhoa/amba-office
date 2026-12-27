/** Every Korean text of the editors. */
import type { OfficeTexts } from "../words";
import { editor } from "./editor.ko";
import { parts } from "./parts.ko";
import { sheet } from "./sheet.ko";
import { slides } from "./slides.ko";
import { word } from "./word.ko";

export const texts: OfficeTexts = { editor, sheet, word, slides, parts };
