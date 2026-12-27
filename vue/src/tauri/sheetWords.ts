/** The texts of the sheet editor for one open file. */
import type { SheetTextKey, SheetTextParams } from "../sheet/sheetEditPorts";
import { sheetText } from "../sheet/sheetMessages";
import type { Words } from "./words";

export const sheetWords =
  ({ texts }: Pick<Words, "texts">) =>
  (key: SheetTextKey, params?: SheetTextParams): string =>
    sheetText(key, params, texts.value.sheet);
