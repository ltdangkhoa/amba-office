/**
 * Sort and AutoFilter together: the right-click items, the format bar's sort menu and filter
 * toggle, and Ctrl+Shift+L. Make `useSheetSort` and `useSheetFilter` first and hand them over; a
 * part whose calls the host lacks has no control.
 */
import { modKey, type FormatControl } from "../format-bar";
import type { SheetMenuItem, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import type { SheetFilter } from "./useSheetFilter";
import type { SheetSort } from "./useSheetSort";

export function useSheetSortFilter<S extends SheetSort, F extends SheetFilter>(o: { sort: S; filter: F; text: (key: SheetTextKey, params?: SheetTextParams) => string }) {
  const { sort, filter } = o;

  function menuItems(): SheetMenuItem[] {
    return [...sort.menuItems(), ...filter.menuItems()];
  }

  /** The format bar's controls: the sort menu and the filter toggle. */
  function barControls(): FormatControl[] {
    const controls: FormatControl[] = [];
    if (sort.offered())
      controls.push({
        kind: "menu",
        id: "sort",
        icon: "mdi:sort",
        label: o.text("canvas_sort_menu"),
        secondary: true,
        disabled: !sort.canEdit(),
        options: [
          { value: "asc", label: o.text("canvas_sort_asc"), icon: "mdi:sort-alphabetical-ascending" },
          { value: "desc", label: o.text("canvas_sort_desc"), icon: "mdi:sort-alphabetical-descending" },
          { value: "custom", label: o.text("canvas_sort_custom"), icon: "mdi:sort", groupStart: true },
        ],
      });
    if (filter.offered())
      controls.push({ kind: "toggle", id: "filter", icon: "mdi:filter-outline", label: o.text("canvas_filter_on"), shortcut: modKey() === "⌘" ? "⇧⌘L" : "Ctrl+Shift+L", secondary: true, disabled: !filter.canEdit(), active: !!filter.state.value });
    return controls.length ? [{ kind: "separator", id: "sep-sort", secondary: true }, ...controls] : [];
  }

  /** Runs a control of `barControls`; false when `id` is not one of them. */
  function runBar(id: string, value?: string): boolean {
    if (id === "sort") {
      if (value === "custom") void sort.custom();
      else if (value === "asc" || value === "desc") void sort.quick(value === "desc");
      return true;
    }
    if (id === "filter") {
      void filter.toggle();
      return true;
    }
    return false;
  }

  /** Grid keys; true when handled. */
  function handleKey(e: KeyboardEvent): boolean {
    if (!filter.handleKey(e)) return false;
    e.preventDefault();
    return true;
  }

  return { sort, filter, menuItems, barControls, runBar, handleKey };
}
