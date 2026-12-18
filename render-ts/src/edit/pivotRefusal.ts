/**
 * The refusals of a pivot write, headless. The host refuses a pivot it cannot write exactly
 * with a message `pivot_<kind>_refused[code]: notice`, where the notice is the host's own text
 * for the owner; nothing was written. These read that notice back so the grid can show it
 * (`canvas_pivot_refused` with `{ reason }`).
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
