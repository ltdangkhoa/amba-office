/** For the sample app and its tests. Nothing here is a promise: it may change with any version. */
export { commands, onSheetComplete, type FontFace, type OfficeError, type OpenedFiles } from "./commands";
export type { OfficeDebug } from "./debug";
export { sheetText } from "../sheet/sheetMessages";
export { deckCommands } from "./deckCommands";
export { office } from "./invoke";
export { wrote as wroteElsewhere } from "./shownFiles";
export type { EditorTextKey } from "./editorMessages";
export { loadedTexts, loadTexts, useWords, wordsOf } from "./words";
