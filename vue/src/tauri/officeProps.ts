/** What an `OfficeEditor` takes and what it tells, for Vue and for `mountOffice`. */
import type { OfficeLocale } from "amba-office-render";
import type { OfficeView, OfficeViewer } from "../document/viewer";
import type { OfficeDebug } from "./debug";
import type { OfficeApp, OfficeToolbar } from "./office";
import type { OfficeState, OfficeStateDetails } from "./officeState";
import type { CellPlace, OfficeFile } from "./openFile";
import type { OfficeTexts } from "./words";

export interface OfficeProps {
  /** The absolute path of the file. The plugin's `allow_folder` says which paths open. */
  path?: string;
  /** In place of `path`: a file the app has opened, as `openFiles` or the Rust side gave it. */
  file?: OfficeFile;
  /** Where a workbook is first shown. */
  startAt?: CellPlace;
  /** The name that new notes and comments are signed with. */
  author?: string;
  /** The language of the texts, such as `vi`: en, vi, ja or ko. Without it that of the browser. */
  language?: string;
  /** How numbers and dates are written: a tag, or the signs themselves. Without it as the plugin says. */
  locale?: OfficeLocale;
  /** The file is only shown. */
  readOnly?: boolean;
  /** The file is only shown, without any bar of ours: the app has its own and drives the file with `view`. */
  viewer?: OfficeViewer;
  /** False: it stays as it is, beside the page, while another editor is in front. */
  shown?: boolean;
  /** Words to use in place of ours. */
  text?: OfficeTexts;
  /** What the app hides, moves and adds in the toolbar of each kind of file. */
  toolbar?: OfficeToolbar;
  /** What the app does itself: notices, questions, links, saved copies. */
  app?: OfficeApp;
  /** What the names of the choices kept in `localStorage` start with. */
  settings?: string;
  /** For the tests in a running app. */
  debug?: OfficeDebug;
}

/** The events, each with what it hands over. */
export interface OfficeEvents {
  /** The state of the file, now and at every change. */
  state: [state: OfficeState, details: OfficeStateDetails];
  /** The file could not be opened, read or copied. `message` is in the person's words. */
  error: [error: { message: string; code?: string }];
  /** The editor could not close, or not save a copy, and says why: bring it to the front. */
  attention: [];
  /** The handle for zoom, pages and find, once there is one and after each change of it; null while there is none. */
  view: [view: OfficeView | null];
}
