/** What `DataValidationDialog` needs of its host. */
import type { CellRule, DataRule } from "amba-office-render";
import type { Ref } from "vue";

export interface DataValidationStart {
  /** The rule of the active cell, with all the cells it is for; null for none. */
  found: CellRule | null;
  /** The selected cells. */
  range: string;
}

export interface DataValidationPort {
  open: Ref<boolean>;
  /** Null while the rule is read. */
  start: Ref<DataValidationStart | null>;
  /** It could not be read. */
  failed: Ref<boolean>;
  /** Gives the cells of `range` the rule, or none; the dialog closes once it is written. */
  save: (range: string, rule: DataRule | null) => Promise<void>;
  close: () => void;
}
