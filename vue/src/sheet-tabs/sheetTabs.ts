/**
 * The sheet tab bar's contract with its host. The bar draws the tabs and runs the user's gestures;
 * the host's model (for example amba-office-render's headless `createSheetTabs` mirrored into
 * Vue refs) holds the list, writes the changes and translates the reasons it owns (Excel's name
 * rules, a format that cannot save an edit).
 */

/** A value the bar reads (a Vue ref or computed). */
export interface Readable<T> {
  readonly value: T;
}

export type SheetTabState = "visible" | "hidden" | "veryHidden";

export interface SheetTabItem {
  name: string;
  state: SheetTabState;
  /** `RRGGBB` of the tab colour. */
  tabColor: string | null;
}

/** Excel's limit on a sheet name. */
export const SHEET_NAME_MAX = 31;

/** Excel's standard tab colours (`RRGGBB`). */
export const SHEET_TAB_COLORS = ["C00000", "FF0000", "FFC000", "FFFF00", "92D050", "00B050", "00B0F0", "0070C0", "002060", "7030A0"];

export interface SheetTabsPort {
  /** The tabs shown, in file order. */
  visible: Readable<readonly SheetTabItem[]>;
  /** The sheets the owner may unhide (hidden, never "very hidden"). */
  hidden: Readable<readonly SheetTabItem[]>;
  /** The sheet list: visible and hidden sheets, never "very hidden". */
  listed: Readable<readonly SheetTabItem[]>;
  /** Every sheet name in file order. */
  names: Readable<readonly string[]>;
  activeName: Readable<string | undefined>;
  /** A sheet change may start now. */
  canEdit: Readable<boolean>;
  /** The owner may change this file's sheets at all (otherwise the bar only switches sheets). */
  editable(): boolean;
  /** Another writer has the file: the bar is read-only for now. */
  readOnly(): boolean;
  select(name: string): void;
  /** Adds a sheet after the active one (Excel's "+"). */
  add(): unknown;
  /** Inserts a new sheet after `name` (the tab menu's "Insert sheet"). */
  insertAfter(name: string): unknown;
  /** Answers false when the file did not take the name: the box keeps it. */
  rename(sheet: string, to: string): unknown;
  remove(sheet: string): unknown;
  duplicate(sheet: string): unknown;
  /** Moves `sheet` to file position `to`. */
  move(sheet: string, to: number): unknown;
  hide(sheet: string): unknown;
  unhide(sheet: string): unknown;
  setColor(sheet: string, color: string | null): unknown;
  /** The file position of `name`. */
  position(name: string): number;
  /** The file position one visible tab to the left or right of `name`, or null at the end. */
  neighbourPosition(name: string, dir: -1 | 1): number | null;
  /** The `#REF!` count deleting `name` would leave, or the host's refusal. */
  refErrorsIfDeleted(name: string): Promise<{ count: number } | { refused: string }>;
  /** Why hiding/unhiding or a tab colour is off for this file, as text for a tooltip; else undefined. */
  offReason(edit: "hide" | "color"): string | undefined;
  /** Why `name` cannot name a sheet among `others`, as text; else null. */
  nameProblem(name: string, others: readonly string[]): string | null;
  /** Tells the user why a delete or hide did not start: the last visible sheet stays. */
  notice(kind: "deleteLast" | "hideLast"): void;
  /** A delete refusal the host shows itself (true: the panel closes); false shows it in the panel. */
  takeRefusal?(refused: string): boolean;
  /** Which file the sheets belong to: a name typed for one never goes into the next. */
  fileKey?(): string;
  /**
   * Another value once another writer changed the file: a tab of the same name may be another sheet
   * then. A name typed before is not written any more until the user picks a tab for it.
   */
  sheetsMark?(): string;
  /** The new name typed for a sheet that is not in the file (yet), null once it is or was given up:
   * a host that closes the file asks for it or keeps it. */
  holdName?(held: HeldSheetName | null): void;
  /** The longest name the rename box takes before its rule shows (default `SHEET_NAME_MAX`). */
  nameMax?: number;
}

export interface HeldSheetName {
  sheet: string;
  name: string;
}

/** The small panel the bar opens above itself. */
export type SheetPanel =
  | { kind: "list" }
  | { kind: "unhide" }
  | { kind: "color"; sheet: string }
  | { kind: "delete"; sheet: string; refs: number | null; refused?: string };

export interface SheetTabMenuItem {
  id: string;
  label: string;
  icon: string;
  disabled: boolean;
  /** Why the item is off, for its tooltip. */
  hint?: string;
  run(): void;
}

/** A right-click on a tab: the host draws the menu at (x, y) and runs the picked item. */
export interface SheetTabMenuRequest {
  x: number;
  y: number;
  sheet: string;
  items: SheetTabMenuItem[];
}
