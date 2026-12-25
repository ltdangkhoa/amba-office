/**
 * A pivot field panel's state as plain data: the four zones (filters, columns, rows, values),
 * the layout and the grand totals, and the moves the panel makes on them. Every function
 * returns a new state; the panel turns a state into the host's edit input with
 * {@link toEditInput}. A field sits on one of filters, columns and rows at most (the host
 * refuses a field twice); a value field may repeat with another aggregate.
 */
import type { PivotAggName, PivotAxis, PivotEditInput, PivotPanel, PivotValue } from "./editTransport.js";

export type Zone = "filters" | "cols" | "rows" | "values";
export const ZONES: Zone[] = ["filters", "cols", "rows", "values"];
export const AGGS: PivotAggName[] = ["sum", "count", "average", "min", "max"];
export type FieldKind = PivotPanel["fields"][number]["kind"];

export interface PivotFieldState {
  filters: string[];
  cols: PivotAxis[];
  rows: PivotAxis[];
  values: PivotValue[];
  layout: PivotPanel["layout"];
  totals: boolean;
}

/** A chip: its zone and position. */
export interface ChipAt {
  zone: Zone;
  index: number;
}

export function stateOf(p: PivotPanel): PivotFieldState {
  return {
    filters: [...p.filters],
    cols: p.cols.map((a) => ({ ...a })),
    rows: p.rows.map((a) => ({ ...a })),
    values: p.values.map((v) => ({ field: v.field, agg: v.agg, format: v.format ?? null })),
    layout: p.layout,
    totals: p.totals,
  };
}

function copy(s: PivotFieldState): PivotFieldState {
  return { ...s, filters: [...s.filters], cols: [...s.cols], rows: [...s.rows], values: [...s.values] };
}

/** The field name of a chip. */
export function chipField(s: PivotFieldState, at: ChipAt): string | undefined {
  if (at.zone === "filters") return s.filters[at.index];
  return s[at.zone][at.index]?.field;
}

export function zoneLength(s: PivotFieldState, z: Zone): number {
  return s[z].length;
}

/** Whether `field` is on any zone (the field list's checkbox). */
export function isUsed(s: PivotFieldState, field: string): boolean {
  return s.filters.includes(field) || s.rows.some((a) => a.field === field) || s.cols.some((a) => a.field === field) || s.values.some((v) => v.field === field);
}

function withoutAxis(s: PivotFieldState, field: string): PivotFieldState {
  const n = copy(s);
  n.filters = n.filters.filter((f) => f !== field);
  n.rows = n.rows.filter((a) => a.field !== field);
  n.cols = n.cols.filter((a) => a.field !== field);
  return n;
}

function insert<T>(list: T[], index: number, item: T): T[] {
  const out = [...list];
  out.splice(Math.max(0, Math.min(index, out.length)), 0, item);
  return out;
}

/** The checkbox: on puts a text or date field in the rows and a number in the values; off removes it everywhere. */
export function toggleField(s: PivotFieldState, field: string, kind: FieldKind, on: boolean): PivotFieldState {
  if (!on) {
    const n = withoutAxis(s, field);
    n.values = n.values.filter((v) => v.field !== field);
    return n;
  }
  if (isUsed(s, field)) return s;
  return kind === "number" ? addTo(s, field, { zone: "values", index: s.values.length }) : addTo(s, field, { zone: "rows", index: s.rows.length });
}

/** Puts `field` at `to`: an axis zone moves it off the other axis zones; the values zone adds a value (a count for text). */
export function addTo(s: PivotFieldState, field: string, to: ChipAt, kind?: FieldKind): PivotFieldState {
  if (to.zone === "values") {
    const n = copy(s);
    n.values = insert(n.values, to.index, { field, agg: kind && kind !== "number" ? "count" : "sum", format: null });
    return n;
  }
  const group = s.rows.find((a) => a.field === field)?.group ?? s.cols.find((a) => a.field === field)?.group ?? null;
  const n = withoutAxis(s, field);
  if (to.zone === "filters") n.filters = insert(n.filters, to.index, field);
  else n[to.zone] = insert(n[to.zone], to.index, { field, group });
  return n;
}

/** Removes the chip at `at`. */
export function removeAt(s: PivotFieldState, at: ChipAt): PivotFieldState {
  const n = copy(s);
  (n[at.zone] as unknown[]).splice(at.index, 1);
  return n;
}

/** Drags or keyboard-moves a chip to `to` (an index in the target zone before the move). */
export function moveChip(s: PivotFieldState, from: ChipAt, to: ChipAt, kind?: FieldKind): PivotFieldState {
  const field = chipField(s, from);
  if (field === undefined) return s;
  if (from.zone === to.zone) {
    const n = copy(s);
    const list = n[from.zone] as unknown[];
    const [item] = list.splice(from.index, 1);
    const at = to.index > from.index ? to.index - 1 : to.index;
    list.splice(Math.max(0, Math.min(at, list.length)), 0, item);
    return n;
  }
  if (from.zone === "values") {
    const n = removeAt(s, from);
    return addTo(n, field, to, kind);
  }
  if (to.zone === "values") return addTo(removeAt(s, from), field, to, kind);
  return addTo(s, field, to, kind);
}

/** One step left or right within a zone (arrow keys). */
export function nudge(s: PivotFieldState, at: ChipAt, delta: -1 | 1): PivotFieldState {
  const to = at.index + delta;
  if (to < 0 || to >= zoneLength(s, at.zone)) return s;
  return moveChip(s, at, { zone: at.zone, index: delta > 0 ? to + 1 : to });
}

export function setAgg(s: PivotFieldState, index: number, agg: PivotAggName): PivotFieldState {
  const n = copy(s);
  n.values[index] = { ...n.values[index], agg };
  return n;
}

export function setFormat(s: PivotFieldState, index: number, format: string | null): PivotFieldState {
  const n = copy(s);
  n.values[index] = { ...n.values[index], format: format?.trim() ? format.trim() : null };
  return n;
}

/** Sets or clears (`null`) the grouping of a row or column chip. */
export function setGroup(s: PivotFieldState, at: ChipAt, group: string | null): PivotFieldState {
  if (at.zone !== "rows" && at.zone !== "cols") return s;
  const n = copy(s);
  n[at.zone][at.index] = { ...n[at.zone][at.index], group };
  return n;
}

/** The grouping `field` has on an axis of the pivot as it was read. */
const savedGroup = (saved: PivotPanel, field: string): string | null => [...saved.rows, ...saved.cols].find((a) => a.field === field)?.group ?? null;

/**
 * `s` with the saved grouping back on every field that groups another one (Years over Date) and has
 * lost it, as when it was taken out and put back. Such a field has no values of its own: it cannot
 * be ungrouped, so without a grouping the host would refuse it.
 */
export function keepGroupFields(s: PivotFieldState, saved: PivotPanel): PivotFieldState {
  const groups = new Set(saved.fields.filter((f) => f.kind === "group").map((f) => f.name));
  const axis = (list: PivotAxis[]) => list.map((a) => (a.group === null && groups.has(a.field) ? { ...a, group: savedGroup(saved, a.field) } : a));
  return { ...s, cols: axis(s.cols), rows: axis(s.rows) };
}

/**
 * The host's input. A grouped chip is `Field:unit`; a chip whose saved grouping was cleared
 * is `{ field, group: null }` so the engine removes it; others are plain names.
 */
export function toEditInput(s: PivotFieldState, saved: PivotPanel): PivotEditInput {
  const axis = (list: PivotAxis[]) => list.map((a) => (a.group ? `${a.field}:${a.group}` : savedGroup(saved, a.field) ? { field: a.field, group: null } : a.field));
  return {
    sheet: saved.sheet,
    name: saved.name,
    rows: axis(s.rows),
    cols: axis(s.cols),
    values: s.values.map((v) => ({ field: v.field, agg: v.agg, format: v.format })),
    filters: [...s.filters],
    layout: s.layout,
    totals: s.totals,
  };
}

/**
 * `s`, arranged on the pivot `was`, for the pivot as it is `now`: the fields it no longer has are left
 * out, and a grouping stays only while its field holds the same kind of values.
 */
export function keepFields(s: PivotFieldState, was: PivotPanel, now: PivotPanel): PivotFieldState {
  const kind = (p: PivotPanel, field: string) => p.fields.find((f) => f.name === field)?.kind;
  const here = (field: string) => kind(now, field) !== undefined;
  const axis = (list: PivotAxis[]) => list.filter((a) => here(a.field)).map((a) => (kind(was, a.field) === kind(now, a.field) ? a : { ...a, group: null }));
  return { ...s, filters: s.filters.filter(here), cols: axis(s.cols), rows: axis(s.rows), values: s.values.filter((v) => here(v.field)) };
}

/** Whether two states ask for the same pivot. */
export function sameState(a: PivotFieldState, b: PivotFieldState): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}
