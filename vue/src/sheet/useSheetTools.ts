/**
 * The sheet toolbar: Home, Insert, Data, View, and Chart while a chart is selected. A host gives the shell and
 * the tools it has, and draws the result with `SheetToolbar`; a tool that is missing has no command. What the cell
 * menu has too is taken from the menu's own entries, so both do the same.
 *
 * Make it after `shell.attach`.
 */
import { computed, shallowRef, toValue, type MaybeRefOrGetter } from "vue";
import { modKey, type FormatControl, type FormatOption } from "../format-bar";
import { useOfficeI18n } from "../i18n";
import { grouped, type ToolCommand, type ToolTab } from "../tool-tabs";
import type { SheetMenuItem, SheetTextKey } from "./sheetEditPorts";
import type { SheetChartTools } from "./useSheetChartTools";
import type { SheetCondFormat } from "./useSheetCondFormat";
import type { SheetDataValidation } from "./useSheetDataValidation";
import type { SheetFilter } from "./useSheetFilter";
import type { SheetFormat } from "./useSheetFormat";
import type { SheetNames } from "./useSheetNames";
import type { SheetNumberCheck } from "./useSheetNumberCheck";
import type { SheetPdfExport } from "./useSheetPdfExport";
import type { SheetPivot } from "./useSheetPivot";
import type { SheetShell } from "./useSheetShell";
import type { SheetSort } from "./useSheetSort";
import { useSheetSortFilter } from "./useSheetSortFilter";
import type { SheetTidy } from "./useSheetTidy";

export interface SheetToolsOptions {
  shell: SheetShell<any>;
  format?: Pick<SheetFormat, "controls" | "visible" | "painter" | "run">;
  /** The entries of the cell menu, as given to `shell.attach`: rows and cells, table, pivot, comment, link, freeze. */
  menuItems?: () => SheetMenuItem[];
  condFormat?: Pick<SheetCondFormat, "offered" | "menu" | "runBar">;
  dataValidation?: Pick<SheetDataValidation, "offered" | "show">;
  names?: Pick<SheetNames, "offered" | "show">;
  sort?: SheetSort;
  filter?: SheetFilter;
  chart?: Pick<SheetChartTools, "barControls" | "runBar"> & Partial<Pick<SheetChartTools, "insertOptions">>;
  numberCheck?: Pick<SheetNumberCheck, "checkable" | "running" | "run">;
  /** Refreshes every pivot of the sheet (`fileAction` of `useSheetPivot`); null on a sheet without one. */
  refreshPivots?: MaybeRefOrGetter<ReturnType<SheetPivot["fileAction"]>>;
  pdf?: Pick<SheetPdfExport, "offered" | "show">;
  tidy?: Pick<SheetTidy, "offered" | "counts" | "disabled" | "ask">;
  /** Test ids of the host's own, by command id; else `fb-<id>`. */
  testids?: Record<string, string>;
}

type Entry = [id: string, fold: number | false];
/** The formats in Home, group by group; the number says how long a command stays in a narrow bar. */
const FORMATS: Entry[][] = [
  [["font", 90], ["size", 100]],
  [["bold", false], ["italic", false], ["underline", false], ["strike", 20], ["fontColor", 80], ["fill", 80]],
  [["borders", 60], ["merge", 40], ["align", 70], ["valign", 30], ["wrap", 40]],
  [["number", 95], ["date", 45], ["thousands", 50], ["decimalsUp", 50], ["decimalsDown", 50]],
];
/** Entries of the cell menu that are one list of the bar. */
const LISTS = {
  insertCells: ["insert-rows-above", "insert-rows-below", "insert-cols-left", "insert-cols-right", "insert-cells", "table-rows-above", "table-rows-below", "table-cols-left", "table-cols-right"],
  deleteCells: ["delete-rows", "delete-cols", "delete-cells", "table-rows-delete", "table-cols-delete"],
  freeze: ["freeze-at", "freeze-row", "freeze-col", "unfreeze"],
};
/** Commands that are one entry of the cell menu, or a submenu of it. */
const ENTRIES: Record<string, string[]> = { clearContents: ["clear-contents"], table: ["table-create", "table-design-menu"], pivot: ["pivot-create"], pivotFields: ["pivot-fields"], comment: ["comment"], link: ["link"] };

export function useSheetTools(o: SheetToolsOptions) {
  const { t: office } = useOfficeI18n();
  const { shell } = o;
  const { editor, grid, sel } = shell;
  const t = (key: SheetTextKey, params?: Record<string, string | number>) => shell.text(key, params);
  const mod = modKey();
  const mac = mod === "⌘";
  const sortFilter = o.sort && o.filter ? useSheetSortFilter({ sort: o.sort, filter: o.filter, text: t }) : null;

  /** A write is on its way: a command then says why nothing happens. The bar does not turn grey: it would flicker with each write. */
  const busy = computed(() => editor.saving.value || editor.commits.value > 0);
  const off = computed(() => !editor.editable.value || editor.readOnly.value || !!editor.editing.value);

  // ─── Entries of the cell menu ───
  const looked = shallowRef(0);
  /** Reads the entries again: a tool may know more by now than when the cell was selected. */
  const refresh = () => void looked.value++;
  /** While a write runs they stay as they were: the menu has them off then. */
  const entries = computed<{ sheet: string | undefined; items: SheetMenuItem[] }>((was) => {
    const sheet = shell.currentSheet.value?.name;
    if (busy.value && was?.sheet === sheet) return was!;
    void [looked.value, sel.ranges.value, sel.active.value, grid.layout.value];
    return { sheet, items: o.menuItems?.() ?? [] };
  });
  const why = (i: SheetMenuItem) => (i.disabled && i.hint ? `${i.label} · ${i.hint}` : i.label);
  const option = (i: SheetMenuItem, groupStart = !!i.separatorBefore): FormatOption => ({ value: i.id, label: why(i), icon: i.icon, active: i.checked, disabled: i.disabled, groupStart });

  /** The entries of `ids` that the menu has now, as one list. */
  function list(id: keyof typeof LISTS, icon: string, label: string, fold: number, disabled: boolean): ToolCommand[] {
    const items = LISTS[id].flatMap((x) => entries.value.items.find((i) => i.id === x) ?? []);
    const table = items.findIndex((i) => i.id.startsWith("table-"));
    return items.length ? [{ kind: "menu", id, icon, label, options: items.map((i, at) => option(i, at > 0 && at === table)), disabled, fold }] : [];
  }
  function entry(id: string, fold: number): ToolCommand[] {
    const i = entries.value.items.find((x) => ENTRIES[id].includes(x.id));
    if (!i) return [];
    const base = { id, icon: i.icon ?? "", label: why(i), disabled: off.value || i.disabled, fold };
    return [i.children ? { kind: "menu", ...base, options: i.children.map((c) => option(c)) } : { kind: "button", ...base }];
  }
  /** Runs the entry as the menu does, made anew for the cells selected now. */
  function runEntry(ids: string[], value?: string) {
    const items = (o.menuItems?.() ?? []).filter((i) => ids.includes(i.id)).flatMap((i) => i.children ?? [i]);
    const item = value === undefined ? items[0] : items.find((i) => i.id === value);
    if (item && !item.disabled) item.run();
  }

  // ─── Tabs ───
  const formats = computed(() => new Map((o.format?.visible.value ? o.format.controls.value : []).map((c) => [c.id, c])));
  const pick = (group: Entry[]): ToolCommand[] =>
    group.flatMap(([id, fold]): ToolCommand[] => {
      const c = formats.value.get(id);
      return c && c.kind !== "separator" ? [{ ...c, disabled: off.value || c.disabled, fold }] : [];
    });
  const commands = (list: FormatControl[]) => list.filter((c): c is ToolCommand => c.kind !== "separator");

  const home = (): ToolCommand[][] => [
    [
      { kind: "button", id: "undo", icon: "mdi:undo", label: office("tool_undo"), shortcut: `${mod}Z`, disabled: off.value || !(editor.undoStack.value.length || busy.value), fold: false },
      { kind: "button", id: "redo", icon: "mdi:redo", label: office("tool_redo"), shortcut: mac ? "⇧⌘Z" : "Ctrl+Y", disabled: off.value || !(editor.redoStack.value.length || busy.value), fold: false },
      ...pick([["painter", 50]]),
    ],
    ...FORMATS.map(pick),
    o.condFormat?.offered() ? [{ kind: "menu", id: "condFormat", icon: "mdi:table-star", label: office("cf_title"), options: o.condFormat.menu(office), disabled: off.value, fold: 35 }] : [],
    [...pick([["cellStyle", 20], ["clear", 10]]), ...entry("clearContents", 10)],
  ];
  function newChart(): ToolCommand[] {
    const options = o.chart?.insertOptions?.() ?? [];
    return options.length ? [{ kind: "menu", id: "insertChart", icon: "mdi:chart-box-outline", label: t("canvas_chart_insert"), options, disabled: off.value, fold: 65 }] : [];
  }
  const insert = (): ToolCommand[][] => [
    [...list("insertCells", "mdi:table-row-plus-after", t("sheet_tool_insert"), 90, off.value), ...list("deleteCells", "mdi:table-row-remove", t("sheet_tool_delete"), 80, off.value)],
    [...entry("table", 70), ...entry("pivot", 60), ...newChart()],
    [...entry("comment", 50), ...entry("link", 50)],
  ];
  const data = (): ToolCommand[][] => {
    const pivots = toValue(o.refreshPivots);
    const name = t("sheet_tool_refresh_pivots");
    return [
      commands(sortFilter?.barControls() ?? []).map((c) => ({ ...c, disabled: off.value, fold: 90 })),
      [
        ...(o.dataValidation?.offered() ? [{ kind: "button" as const, id: "dataValidation", icon: "mdi:form-dropdown", label: office("dv_title"), disabled: off.value, fold: 55 }] : []),
        ...(o.names?.offered() ? [{ kind: "button" as const, id: "names", icon: "mdi:tag-text-outline", label: office("nm_title"), disabled: off.value, fold: 52 }] : []),
      ],
      [
        ...(o.numberCheck?.checkable() ? [{ kind: "button" as const, id: "checkNumbers", icon: "mdi:calculator-variant-outline", label: t("sheet_tool_check_numbers"), disabled: o.numberCheck.running.value, fold: 60 }] : []),
        ...(pivots ? [{ kind: "button" as const, id: "refreshPivots", icon: "mdi:table-refresh", label: pivots.disabled ? `${name} · ${pivots.title}` : name, disabled: pivots.disabled, fold: 70 }] : []),
        ...entry("pivotFields", 65),
      ],
      o.tidy?.offered() ? [{ kind: "button", id: "tidy", icon: "mdi:broom", label: t("canvas_tidy"), disabled: o.tidy.disabled.value, fold: 50 }] : [],
    ];
  };
  const view = (): ToolCommand[][] => [
    [{ kind: "custom", id: "zoom", label: office("tool_zoom"), fold: 90 }],
    list("freeze", "mdi:snowflake", t("ctx_menu_view"), 80, !!editor.editing.value),
    o.pdf?.offered() ? [{ kind: "button", id: "exportPdf", icon: "mdi:file-pdf-box", label: t("sheet_pdf_export"), fold: 70 }] : [],
  ];

  const named = (groups: ToolCommand[][]) => groups.map((g) => g.map((c) => (o.testids?.[c.id] ? { ...c, testid: o.testids[c.id] } : c)));
  const tabs = computed<ToolTab[]>(() => {
    const can = editor.editable.value;
    const chart = can ? commands(o.chart?.barControls() ?? []) : [];
    const tab = (id: string, label: string, groups: ToolCommand[][], more: Partial<ToolTab> = {}): ToolTab => ({ id, label, controls: grouped(id, named(groups)), ...more });
    return [
      ...(can ? [tab("home", office("tool_tab_home"), home()), tab("insert", office("tool_tab_insert"), insert())] : []),
      ...(can ? [tab("data", office("tool_tab_data"), data(), o.tidy?.offered() ? { help: t("canvas_tidy_tip", o.tidy.counts()) } : {})] : []),
      tab("view", office("tool_tab_view"), view()),
      ...(chart.length ? [tab("chart", office("tool_tab_chart"), [chart.map((c) => ({ ...c, disabled: off.value || c.disabled, fold: 50 }))], { context: true })] : []),
    ];
  });
  const end = computed<ToolCommand[]>(() => named([[{ kind: "button", id: "find", icon: "mdi:magnify", label: t("canvas_menu_find"), shortcut: `${mod}F` }]])[0]);

  // ─── Commands ───
  /** These run at once: what waits for a write says so itself, or does not mind it. */
  const now: Record<string, () => unknown> = {
    undo: () => editor.undo(),
    redo: () => editor.redo(),
    find: () => shell.find.open(),
    checkNumbers: () => o.numberCheck?.run(),
    refreshPivots: () => toValue(o.refreshPivots)?.run(),
    exportPdf: () => o.pdf?.show(),
    tidy: () => o.tidy?.ask(),
  };
  function run(id: string, value?: string) {
    if (now[id]) return void now[id]();
    // The painter can be let go at any time.
    if (busy.value && !(id === "painter" && o.format?.painter.value)) return shell.showNotice(t("canvas_edit_busy_notice"), "warn", 4000);
    if (id in LISTS) return runEntry(LISTS[id as keyof typeof LISTS], value);
    if (ENTRIES[id]) return runEntry(ENTRIES[id], value);
    if (o.condFormat?.runBar(id, value)) return;
    if (id === "dataValidation") return void o.dataValidation?.show();
    if (id === "names") return void o.names?.show();
    if (!o.chart?.runBar(id, value) && !sortFilter?.runBar(id, value)) void o.format?.run(id, value);
  }

  return { shell, tabs, end, disabled: off, run, refresh };
}

/** The model of the sheet toolbar, for `SheetToolbar`. */
export type SheetToolbarModel = ReturnType<typeof useSheetTools>;
