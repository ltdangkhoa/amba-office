/**
 * The refusals of a pivot write, headless. The host refuses a pivot it cannot write exactly
 * with a message `pivot_<kind>_refused[code]: notice`, where the notice is the host's own text
 * for the owner; nothing was written. These read that notice back so the grid can show it
 * (`canvas_pivot_refused` with `{ reason }`).
 *
 * A refusal may also carry a `code` of `PIVOT_REFUSALS` and the values its sentence names
 * (`params`). `pivotRefusalText` then words it in the user's language; the host's own text stays
 * for a refusal without a code, with an unknown one, or with a value missing.
 */

/** Which pivot write a refusal message belongs to. */
export type PivotWrite = "refresh" | "create" | "edit";

/** The owner notice of a `pivot_<write>_refused[code]: notice` message, or null. */
export function pivotRefusalOf(write: PivotWrite, message: string): string | null {
  const m = new RegExp(`pivot_${write}_refused\\[[a-z_]+\\]:\\s*(.+)$`, "s").exec(message);
  return m ? m[1].trim() : null;
}

/** The owner notice of a refresh refusal (`pivot_refresh_refused[code]: notice`), or null. */
export function pivotRefusal(message: string): string | null {
  return pivotRefusalOf("refresh", message);
}

/** The owner notice of a create refusal (`pivot_create_refused[code]: notice`), or null. */
export function pivotCreateRefusal(message: string): string | null {
  return pivotRefusalOf("create", message);
}

/** The owner notice of a field panel edit's refusal (`pivot_edit_refused[code]: notice`), or null. */
export function pivotEditRefusal(message: string): string | null {
  return pivotRefusalOf("edit", message);
}

/** The notice a refused pivot write shows, with `{ reason }` (a warning). */
export type PivotRefusedKey = "canvas_pivot_refused";

/** What a refusal carries beside its text; all of it may be missing. */
export interface PivotRefusalInfo {
  /** Which refusal it is (`PIVOT_REFUSALS`). */
  code?: string | null;
  /** The values the text names, such as a cell or a field. */
  params?: Record<string, string> | null;
}

/** The texts of the refusals. `_refresh` and `_edit` take `{ feature }`, one of the `_feature_` texts. */
export type PivotRefusalKey =
  | "canvas_pivot_refusal_aggregate"
  | "canvas_pivot_refusal_cache_shared"
  | "canvas_pivot_refusal_duplicate_header"
  | "canvas_pivot_refusal_edit"
  | "canvas_pivot_refusal_empty_header"
  | "canvas_pivot_refusal_feature_calc_field"
  | "canvas_pivot_refusal_feature_calc_item"
  | "canvas_pivot_refusal_feature_consolidation"
  | "canvas_pivot_refusal_feature_custom_aggregate"
  | "canvas_pivot_refusal_feature_custom_subtotal"
  | "canvas_pivot_refusal_feature_date_grouping"
  | "canvas_pivot_refusal_feature_date_grouping_days"
  | "canvas_pivot_refusal_feature_external_source"
  | "canvas_pivot_refusal_feature_group_labels"
  | "canvas_pivot_refusal_feature_item_grouping"
  | "canvas_pivot_refusal_feature_layout"
  | "canvas_pivot_refusal_feature_no_data_field"
  | "canvas_pivot_refusal_feature_number_grouping"
  | "canvas_pivot_refusal_feature_show_as"
  | "canvas_pivot_refusal_feature_source_changed"
  | "canvas_pivot_refusal_feature_value_filter"
  | "canvas_pivot_refusal_feature_value_sort"
  | "canvas_pivot_refusal_feature_values_position"
  | "canvas_pivot_refusal_field_twice"
  | "canvas_pivot_refusal_general"
  | "canvas_pivot_refusal_group_field"
  | "canvas_pivot_refusal_group_needs_dates"
  | "canvas_pivot_refusal_growth_blocked"
  | "canvas_pivot_refusal_layout_edit"
  | "canvas_pivot_refusal_no_rows"
  | "canvas_pivot_refusal_no_values"
  | "canvas_pivot_refusal_overlap_cell"
  | "canvas_pivot_refusal_overlap_cell_edit"
  | "canvas_pivot_refusal_overlap_pivot"
  | "canvas_pivot_refusal_overlap_pivot_edit"
  | "canvas_pivot_refusal_refresh"
  | "canvas_pivot_refusal_source_changed_edit"
  | "canvas_pivot_refusal_too_big"
  | "canvas_pivot_refusal_value_field";

interface PivotRefusalRule {
  writes: readonly PivotWrite[];
  /** The `params` the text needs. */
  fields: readonly string[];
  /** The text, for every write or by write. `_general` takes the host's own text as `{ reason }`. */
  text?: PivotRefusalKey | Partial<Record<PivotWrite, PivotRefusalKey>>;
  /** What the pivot uses, for a write without a text of its own. */
  feature?: PivotRefusalKey;
}

/** Every code a pivot refusal can carry (the crate's `schema/pivot-refusals.v1.json`). */
export const PIVOT_REFUSALS: Readonly<Record<string, PivotRefusalRule>> = {
  custom_subtotal: { writes: ["refresh", "edit"], fields: [], feature: "canvas_pivot_refusal_feature_custom_subtotal" },
  custom_aggregate: { writes: ["refresh", "edit"], fields: [], feature: "canvas_pivot_refusal_feature_custom_aggregate" },
  calc_item: { writes: ["refresh", "edit"], fields: [], feature: "canvas_pivot_refusal_feature_calc_item" },
  calc_field: { writes: ["refresh", "edit"], fields: [], feature: "canvas_pivot_refusal_feature_calc_field" },
  show_as: { writes: ["refresh", "edit"], fields: [], feature: "canvas_pivot_refusal_feature_show_as" },
  value_filter: { writes: ["refresh", "edit"], fields: [], feature: "canvas_pivot_refusal_feature_value_filter" },
  value_sort: { writes: ["refresh", "edit"], fields: [], feature: "canvas_pivot_refusal_feature_value_sort" },
  item_grouping: { writes: ["refresh", "edit"], fields: [], feature: "canvas_pivot_refusal_feature_item_grouping" },
  date_grouping: { writes: ["refresh", "edit"], fields: [], feature: "canvas_pivot_refusal_feature_date_grouping" },
  date_grouping_days: { writes: ["refresh", "edit"], fields: [], feature: "canvas_pivot_refusal_feature_date_grouping_days" },
  number_grouping: { writes: ["refresh", "edit"], fields: [], feature: "canvas_pivot_refusal_feature_number_grouping" },
  consolidation: { writes: ["refresh", "edit"], fields: [], feature: "canvas_pivot_refusal_feature_consolidation" },
  external_source: { writes: ["refresh", "edit"], fields: [], feature: "canvas_pivot_refusal_feature_external_source" },
  no_data_field: { writes: ["refresh", "edit"], fields: [], feature: "canvas_pivot_refusal_feature_no_data_field" },
  values_position: { writes: ["refresh", "edit"], fields: [], feature: "canvas_pivot_refusal_feature_values_position" },
  layout: { writes: ["refresh", "edit"], fields: [], feature: "canvas_pivot_refusal_feature_layout" },
  source_changed: { writes: ["refresh", "edit"], fields: [], text: { edit: "canvas_pivot_refusal_source_changed_edit" }, feature: "canvas_pivot_refusal_feature_source_changed" },
  group_labels: { writes: ["refresh"], fields: [], feature: "canvas_pivot_refusal_feature_group_labels" },
  growth_blocked: { writes: ["refresh"], fields: ["cell"], text: "canvas_pivot_refusal_growth_blocked" },
  layout_edit: { writes: ["edit"], fields: [], text: "canvas_pivot_refusal_layout_edit" },
  empty_header: { writes: ["create"], fields: ["cell"], text: "canvas_pivot_refusal_empty_header" },
  duplicate_header: { writes: ["create"], fields: ["field"], text: "canvas_pivot_refusal_duplicate_header" },
  no_rows: { writes: ["create", "edit"], fields: [], text: "canvas_pivot_refusal_no_rows" },
  no_values: { writes: ["create", "edit"], fields: [], text: "canvas_pivot_refusal_no_values" },
  too_big: { writes: ["create", "edit"], fields: [], text: "canvas_pivot_refusal_too_big" },
  field_twice: { writes: ["create", "edit"], fields: ["field"], text: "canvas_pivot_refusal_field_twice" },
  aggregate: { writes: ["create", "edit"], fields: ["aggregate"], text: "canvas_pivot_refusal_aggregate" },
  group_needs_dates: { writes: ["create", "edit"], fields: ["field"], text: "canvas_pivot_refusal_group_needs_dates" },
  value_field: { writes: ["edit"], fields: ["field"], text: "canvas_pivot_refusal_value_field" },
  group_field: { writes: ["edit"], fields: ["field"], text: "canvas_pivot_refusal_group_field" },
  cache_shared: { writes: ["edit"], fields: [], text: "canvas_pivot_refusal_cache_shared" },
  overlap_pivot: { writes: ["create", "edit"], fields: ["pivot", "range"], text: { create: "canvas_pivot_refusal_overlap_pivot", edit: "canvas_pivot_refusal_overlap_pivot_edit" } },
  overlap_cell: { writes: ["create", "edit"], fields: ["cell"], text: { create: "canvas_pivot_refusal_overlap_cell", edit: "canvas_pivot_refusal_overlap_cell_edit" } },
  source: { writes: ["create"], fields: [], text: "canvas_pivot_refusal_general" },
  no_data: { writes: ["create"], fields: [], text: "canvas_pivot_refusal_general" },
  unknown_field: { writes: ["create", "edit"], fields: [], text: "canvas_pivot_refusal_general" },
  group_needs_numbers: { writes: ["create", "edit"], fields: [], text: "canvas_pivot_refusal_general" },
  group_range: { writes: ["create", "edit"], fields: [], text: "canvas_pivot_refusal_general" },
  format: { writes: ["refresh", "create", "edit"], fields: [], text: "canvas_pivot_refusal_general" },
  unreadable: { writes: ["refresh"], fields: [], text: "canvas_pivot_refusal_general" },
};

/** The refusal `info` of a `write` in the words of `text`; `reason`, the host's own text, when it cannot be worded. */
export function pivotRefusalText(write: PivotWrite, reason: string, info: PivotRefusalInfo | null | undefined, text: (key: PivotRefusalKey, params?: Record<string, string>) => string): string {
  const code = info?.code ?? "";
  const rule = Object.prototype.hasOwnProperty.call(PIVOT_REFUSALS, code) ? PIVOT_REFUSALS[code] : null;
  if (!rule?.writes.includes(write)) return reason;
  const params: Record<string, string> = {};
  for (const field of rule.fields) {
    const value = info?.params?.[field];
    if (typeof value !== "string") return reason;
    params[field] = value;
  }
  const own = typeof rule.text === "string" ? rule.text : rule.text?.[write];
  if (own) return text(own, own === "canvas_pivot_refusal_general" ? { reason } : params);
  if (!rule.feature || write === "create") return reason;
  return text(`canvas_pivot_refusal_${write}`, { feature: text(rule.feature) });
}
