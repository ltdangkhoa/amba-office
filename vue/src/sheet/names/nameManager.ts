/** What `NameManagerDialog` needs of its host. */
import type { NameChange, NameItem } from "amba-office-render";
import type { Ref } from "vue";

export interface NameManagerPort {
  open: Ref<boolean>;
  /** Null while the names are read. */
  names: Readonly<Ref<readonly NameItem[] | null>>;
  /** They could not be read. */
  failed: Readonly<Ref<boolean>>;
  /** Every sheet of the file. */
  sheets: () => readonly string[];
  /** The shown sheet. */
  sheet: () => string;
  /** The selected cells as a reference, for a new name; empty for several ranges. */
  selected: () => string;
  /** Writes the change; true when it is written. */
  change: (to: NameChange) => Promise<boolean>;
  /** Shows the cells of a name. */
  go: (name: NameItem) => void;
  close: () => void;
}
