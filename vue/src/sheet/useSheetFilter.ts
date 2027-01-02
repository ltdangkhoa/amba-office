/**
 * AutoFilter in the canvas grid. The host reads the sheet's filters (`readFilters`, again for every
 * file version, so a file that already has one shows its buttons) and writes every change as one
 * edit (`filter`): on (the header row of the selection or the current region), off, or one column's
 * values; rows that do not pass are hidden through the sheet's hidden rows.
 *
 * - Ctrl+Shift+L / ⌘⇧L, the right-click menu and the format bar toggle the filter: in a table its
 *   own filter buttons (the table's `<autoFilter>`), elsewhere the sheet's filter. A sheet shows the
 *   buttons of every filter it has.
 * - Each header cell of the filter shows a ▾ button (a funnel on a filtered column); it opens the
 *   popover: sort A→Z / Z→A (the sort over the filter range), a search box, the checklist of the
 *   column's shown values with "(Blanks)" and "(Select all)", OK / Cancel.
 *
 * One undo step per change: undo restores the revision snapshot, redo writes it again.
 *
 * Without the host's `readFilters`, `readFilterValues` and `filter` there are no buttons, entries or
 * keys.
 *
 * The rules live in amba-office-render's headless `createAutoFilter`; this composable hands it the
 * host's calls, asks the host for the texts, mirrors the core's state into Vue refs and keeps the
 * refresh watch. The buttons and the popover are drawn by `AutoFilterLayer`; the returned model is
 * its `AutoFilterPort`, with `rules` (`sheetFilterRules` with the host's signs).
 */
import { computed, getCurrentInstance, onBeforeUnmount, shallowRef, watch, type Ref } from "vue";
import {
  activeFilters,
  createAutoFilter,
  FILTER_DATE_MODES,
  FILTER_DATE_OPS,
  FILTER_NUMBER_MODES,
  FILTER_NUMBER_OPS,
  FILTER_TEXT_OPS,
  filterButtons,
  filterRuleDraft,
  filterRuleOf,
  filterTarget,
  layoutTableFilters,
  type ActiveFilter,
  type CellRect,
  type FilterButton,
  type GridCell,
  type LayoutFilterTable,
  type SheetGeometry,
  type ViewState,
  type OfficeLocale,
} from "amba-office-render";
import { ICON_SETS, paintGraphic, type FilterIcon } from "amba-office-render";
import type { FilterRuleModel } from "../sort-filter";
import type { SheetEditTransport, SheetFileInfo, SheetMenuItem, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import type { SheetSort } from "./useSheetSort";
import { fileMark, watchCells, type SheetStructureEditor } from "./useSheetStructure";

/**
 * The number, date and text rule form's model: amba-office-render's draft and rule functions and its mode
 * and operator lists. The form labels them with its own strings (render's `canvas_filter_op_*` /
 * `_mode_*` / `_dyn_*` keys without `canvas_`).
 */
export const sheetFilterRules: FilterRuleModel = filterRules(() => undefined);

/** The rule form's model for a person who types numbers with the signs of `locale`. */
function filterRules(locale: () => OfficeLocale | undefined): FilterRuleModel {
  return {
    draft: (kind, column) => filterRuleDraft(kind, column, locale()),
    ruleOf: (kind, draft) => filterRuleOf(kind, draft, locale()),
    numberModes: FILTER_NUMBER_MODES,
    dateModes: FILTER_DATE_MODES,
    numberOps: FILTER_NUMBER_OPS,
    dateOps: FILTER_DATE_OPS,
    textOps: FILTER_TEXT_OPS,
  };
}

export interface SheetFilterOptions {
  editor: SheetStructureEditor;
  /** The host's reads and writes of the shown file. */
  edit: Pick<SheetEditTransport, "readFilters" | "readFilterValues" | "filter" | "revertOwnerEdit">;
  file: Pick<SheetFileInfo, "has" | "key">;
  /** The popover's sort (`useSheetSort`). */
  sort: Pick<SheetSort, "run">;
  sheetName: () => string | undefined;
  locale: () => OfficeLocale;
  /** The version of the layout on screen: a new one reads the filters again. */
  fileVersion: () => string | undefined;
  geometry: Readonly<Ref<SheetGeometry | null>>;
  view: Readonly<Ref<ViewState>>;
  selection: () => CellRect;
  active: () => GridCell;
  /** The layout's tables: those with a filter show their ▾ buttons before the filters are read. */
  tables?: () => readonly LayoutFilterTable[] | null | undefined;
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void;
}

/** Draws an icon of a conditional format as a cell shows it, `size` pixels high and wide. */
function drawIcon(canvas: HTMLCanvasElement, icon: FilterIcon, size: number) {
  const ctx = canvas.getContext("2d");
  const set = ICON_SETS.findIndex(([name]) => name === icon.set);
  if (!ctx || set < 0) return;
  const dpr = window.devicePixelRatio || 1;
  canvas.width = canvas.height = size * dpr;
  canvas.style.width = canvas.style.height = `${size}px`;
  ctx.scale(dpr, dpr);
  paintGraphic(ctx, { kind: "icon", set, index: icon.index }, -1, 0, size, size);
}

export function useSheetFilter(o: SheetFilterOptions) {
  /** The file can be filtered here. The calls are looked up when they are needed. */
  const offered = () => !!o.edit.readFilters && !!o.edit.readFilterValues && !!o.edit.filter && o.editor.editable.value;

  const core = createAutoFilter({
    // They only run while `offered`, so the calls are there.
    transport: {
      readFilters: (sheet) => o.edit.readFilters!(sheet),
      readFilterValues: (...at) => o.edit.readFilterValues!(...at),
      filter: (...write) => o.edit.filter!(...write),
      revertOwnerEdit: (id, base) => o.edit.revertOwnerEdit(id, base),
    },
    writer: { send: (call, shown, refused) => o.editor.send(call, shown, refused), record: o.editor.record },
    sort: { run: (spec, at) => o.sort.run(spec, at) },
    sheetName: o.sheetName,
    fileMark: fileMark(o.file, o.editor),
    cellsMoved: o.editor.cellsMoved,
    locale: o.locale,
    fileVersion: o.fileVersion,
    selection: o.selection,
    active: o.active,
    hasFile: () => o.file.has(),
    editable: offered,
    readOnly: () => o.editor.readOnly.value,
    editing: () => !!o.editor.editing.value,
    saving: () => o.editor.saving.value,
    notify: o.notify,
    tables: o.tables,
  });
  // The core's state, mirrored: a new object after every change.
  const mirror = shallowRef(core.state());
  core.onChange((s) => (mirror.value = s));

  /** Every filter of the sheet that is on. */
  // The core's own list: the read filters, or the layout tables' buttons until they are read.
  const filters = computed<ActiveFilter[]>(() => (mirror.value.sheetFilters ? activeFilters(mirror.value.sheetFilters) : offered() ? layoutTableFilters(o.tables?.()) : []));
  /** The filter of the active cell's target, if it is on. */
  const state = computed(() => filterTarget(mirror.value.sheetFilters, o.active()).filter);
  const popover = computed(() => mirror.value.popover);

  watch(() => [o.file.key(), o.sheetName(), o.fileVersion(), offered()] as const, () => void core.refresh(), { immediate: true });
  watchCells(o.editor, core.cellsChanged);
  if (getCurrentInstance()) onBeforeUnmount(() => core.dispose());

  const buttons = computed<FilterButton[]>(() => filterButtons(o.geometry.value, o.view.value, filters.value));

  /** Ctrl+Shift+L / ⌘⇧L; true when handled (the default is then prevented). */
  const handleKey = (e: KeyboardEvent): boolean => core.handleKey(e);

  function menuItems(): SheetMenuItem[] {
    return core.menu().map((m) => ({ id: m.id, label: o.text(m.labelKey), icon: m.icon, disabled: m.disabled, run: m.run }));
  }

  return {
    state,
    filters,
    buttons,
    popover,
    toggle: core.toggle,
    openFor: core.openFor,
    close: core.close,
    apply: core.apply,
    applyRule: core.applyRule,
    applyColor: core.applyColor,
    applyIcon: core.applyIcon,
    drawIcon,
    clear: core.clear,
    clearAll: core.clearAll,
    reapply: core.reapply,
    filterByCell: core.filterByCell,
    sortBy: core.sortBy,
    rules: filterRules(o.locale),
    handleKey,
    menuItems,
    canEdit: core.canEdit,
    offered,
  };
}

export type SheetFilter = ReturnType<typeof useSheetFilter>;
