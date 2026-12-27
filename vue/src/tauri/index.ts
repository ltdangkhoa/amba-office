/**
 * Editors of files in a Tauri app, over the plugin `tauri-plugin-amba-office`: `OfficeEditor` takes a file and shows
 * its editor, and `mountOffice` does so on a page without Vue. The guide is docs/TAURI.md.
 */
import { commands, type OpenedFiles } from "./commands";

export { default as OfficeEditor } from "./OfficeEditor.vue";
export { mountOffice, type MountedOffice, type OfficeListeners } from "./mountOffice";
export { guardWindow } from "./guardWindow";
export { canCloseAll } from "./shownFiles";
export { officeErrorText, type OfficeTexts } from "./words";
export type { OfficeApp, OfficeToolbar } from "./office";
export type { OfficeEvents, OfficeProps } from "./officeProps";
export type { OfficeState, OfficeStateDetails } from "./officeState";
export type { CellPlace, OfficeFile, OfficeNotice } from "./openFile";
export type { OfficeView, OfficeViewer, OfficeViewFind, OfficeViewParts, OfficeViewZoom } from "../document/viewer";
export type { OpenedFiles } from "./commands";

/** Shows the system's dialog and opens the chosen files, each for an `OfficeEditor`. No file when the person cancelled. */
export const openFiles = (): Promise<OpenedFiles> => commands.openDialog();

/** The licences of the fonts that come with the plugin. An app has to show them. */
export const fontLicences = (): Promise<{ name: string; text: string }[]> => commands.licences();
