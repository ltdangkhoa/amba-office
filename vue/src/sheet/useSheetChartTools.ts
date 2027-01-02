/**
 * The chart tools of the sheet editor, over the headless `createChartEdit`: a click selects a chart
 * (`useSheetDrawings`), then
 *
 * - the format bar shows the chart's controls at its front (title, axis titles, legend, chart type,
 *   select data);
 * - a right-click on the chart opens a menu with the same entries; Shift+F10 opens it for the
 *   selected chart.
 *
 * Each pick is one write and one undo step; the chart stays selected after it. A title or a range is
 * asked for (`ask`); "None" removes a title, an axis title or the legend. The questions open on the
 * chart's current title, axis title or series ranges, and the type and legend menus tick its current
 * choice, from the chart's summary (`GridChart.chart`), which the reload after each write refreshes.
 * Pie and doughnut charts have no axes, so their axis title entries are off. On .xls and .xlsb every
 * entry is off with the reason.
 */
import { CHART_TYPE_NAMES, type ChartEdit, type ChartLegendPosition, type ChartTypeName, type GridChart, type SheetChartSummary, type ShownChartEdit } from "amba-office-render";
import type { FormatControl, FormatOption } from "../format-bar";
import type { SheetFileInfo, SheetMenuItem, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import type { SheetQuestions } from "./sheetQuestions";

/** Legend places in the menu's order; "none" removes the legend. */
export const LEGEND_PLACES: ReadonlyArray<ChartLegendPosition | "none"> = ["none", "right", "top", "left", "bottom", "top_right"];

const TYPE_ICONS: Partial<Record<ChartTypeName, string>> = {
  column: "mdi:chart-bar",
  column_stacked: "mdi:chart-bar-stacked",
  bar: "mdi:chart-bar",
  line: "mdi:chart-line",
  line_stacked: "mdi:chart-line-stacked",
  pie: "mdi:chart-pie",
  doughnut: "mdi:chart-donut",
  area: "mdi:chart-areaspline",
  area_stacked: "mdi:chart-areaspline-variant",
  scatter: "mdi:chart-scatter-plot",
};

/** One typed "Select data" answer: the series (0-based), its values and, when given, its categories. */
export interface SeriesInput {
  series: number;
  values: string;
  categories?: string;
}

const A1_RANGE = /^(?:(?:'[^']+'|[^'!:;=\s]+)!)?\$?[A-Z]{1,3}\$?\d{1,7}(?::\$?[A-Z]{1,3}\$?\d{1,7})?$/i;

/** Whether `s` reads as one A1 range, sheet-qualified or not (`B2:B6`, `'My sheet'!$B$2:$B$6`). */
export const isA1Range = (s: string): boolean => A1_RANGE.test(s.trim());

/** The prefill of the "Select data" prompt for series 1: `values; categories`, "" for typed-in data. */
export function seriesPrefill(chart: SheetChartSummary | undefined): string {
  const s = chart?.series[0];
  if (!s?.values) return "";
  return s.categories ? `${s.values}; ${s.categories}` : s.values;
}

/** Whether a chart of this type has axes (pie and doughnut have none). */
const hasAxes = (chart: SheetChartSummary | undefined) => chart?.type !== "pie" && chart?.type !== "doughnut";

/**
 * Parses a "Select data" answer: `B2:B6` (series 1's values), `B2:B6; A2:A6` (with its category
 * labels) and `2 = C2:C6` (series 2). A leading `=` on a range is allowed. Null when it is not
 * one of these.
 */
export function parseSeriesInput(text: string): SeriesInput | null {
  let s = text.trim();
  let series = 0;
  const numbered = /^(\d{1,2})\s*=\s*(.+)$/.exec(s);
  if (numbered) {
    series = Number(numbered[1]) - 1;
    s = numbered[2];
    if (series < 0) return null;
  }
  const parts = s.split(";").map((p) => p.trim().replace(/^=\s*/, ""));
  if (parts.length > 2 || !parts.every(isA1Range)) return null;
  return parts[1] ? { series, values: parts[0], categories: parts[1] } : { series, values: parts[0] };
}

export interface SheetChartToolsOptions {
  /** The selected drawing (any kind); the tools act only on a chart. */
  selected: () => GridChart | null;
  edit: ChartEdit & Partial<Pick<ShownChartEdit, "pinned">>;
  /** The host can write charts; false shows no tool. Default: true. */
  offered?: () => boolean;
  /** The sheet shown. */
  sheetName?: () => string | undefined;
  /** Whether a chart may be written now. */
  canEdit: () => boolean;
  file: Pick<SheetFileInfo, "binaryExt">;
  /** Keeps the chart at `anchor` selected across the reload its write causes. */
  keep: (anchor: number) => void;
  /** Draws a new chart of the selected cells. */
  insert?: { offered: () => boolean; add: (type: ChartTypeName) => Promise<boolean> };
  ask: Pick<SheetQuestions, "prompt">;
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void;
}

export function useSheetChartTools(o: SheetChartToolsOptions) {
  const offered = () => o.offered?.() ?? true;
  const chart = () => {
    const c = o.selected();
    return c && c.kind === "chart" && c.anchor >= 0 ? c : null;
  };
  const binary = () => o.file.binaryExt();
  /** Off on a binary file (with the reason) or while the file cannot be written. */
  function state(tip?: SheetTextKey): Pick<SheetMenuItem, "disabled" | "hint"> {
    const ext = binary();
    if (ext) return { disabled: true, hint: o.text("binary_off_chart_tools", { ext }) };
    return { disabled: !o.canEdit(), ...(tip ? { hint: o.text(tip) } : {}) };
  }
  /** Runs one write on chart `c`, keeping it selected after the reload. */
  function write(c: GridChart, run: (edit: ChartEdit, anchor: number) => Promise<boolean>): Promise<boolean> {
    if (binary() || !o.canEdit()) return Promise.resolve(false);
    o.keep(c.anchor);
    return run(o.edit, c.anchor);
  }

  /**
   * The same for a command that asks first, taken before its prompt: the write goes to the sheet
   * of that moment, and is refused with its notice when the file was changed since.
   */
  function pinned(): typeof write {
    const edit = o.edit.pinned?.() ?? o.edit;
    const sheet = o.sheetName?.();
    return (c, run) => {
      if (binary()) return Promise.resolve(false);
      // On another sheet the same number is another chart.
      if (o.canEdit() && sheet === o.sheetName?.()) o.keep(c.anchor);
      return run(edit, c.anchor);
    };
  }

  /**
   * A title prompt opened on `current`: the new text, null to remove the title (an emptied
   * prompt that had one), or undefined for Cancel, an unchanged text or an empty prompt.
   */
  async function askText(title: SheetTextKey, label: SheetTextKey, current: string | null | undefined): Promise<string | null | undefined> {
    const value = await o.ask.prompt({ title: o.text(title), inputLabel: o.text(label), defaultValue: current ?? "", confirmLabel: o.text("canvas_chart_apply"), cancelLabel: o.text("btn_cancel") });
    if (value == null) return undefined;
    const text = value.trim();
    if (!text) return current ? null : undefined;
    return text === current ? undefined : text;
  }

  async function editTitle(c: GridChart): Promise<boolean> {
    const send = pinned();
    const text = await askText("canvas_chart_title_edit", "canvas_chart_title_label", c.chart?.title);
    return text !== undefined && send(c, (e, a) => e.setTitle(a, text));
  }

  async function editAxisTitle(c: GridChart, axis: "category" | "value"): Promise<boolean> {
    const send = pinned();
    const text = await askText(axis === "category" ? "canvas_chart_axis_category" : "canvas_chart_axis_value", "canvas_chart_title_label", c.chart?.axisTitles[axis]);
    return text !== undefined && send(c, (e, a) => e.setAxisTitle(a, axis, text));
  }

  async function selectData(c: GridChart): Promise<boolean> {
    const send = pinned();
    const value = await o.ask.prompt({
      title: o.text("canvas_chart_data"),
      message: o.text("canvas_chart_data_tip"),
      inputLabel: o.text("canvas_chart_data_label"),
      placeholder: "B2:B6; A2:A6",
      defaultValue: seriesPrefill(c.chart),
      confirmLabel: o.text("canvas_chart_apply"),
      cancelLabel: o.text("btn_cancel"),
    });
    if (value == null || !value.trim() || value.trim() === seriesPrefill(c.chart)) return false;
    const input = parseSeriesInput(value);
    if (!input) {
      o.notify("canvas_chart_range_invalid", { range: value.trim() }, true);
      return false;
    }
    return send(c, (e, a) => e.setSeriesRange(a, input.series, input.values, input.categories));
  }

  const setType = (c: GridChart, type: ChartTypeName) => write(c, (e, a) => e.setType(a, type));
  const setLegend = (c: GridChart, place: ChartLegendPosition | "none") => write(c, (e, a) => e.setLegend(a, place === "none" ? null : place));
  const removeTitle = (c: GridChart) => write(c, (e, a) => e.setTitle(a, null));
  const removeAxisTitle = (c: GridChart, axis: "category" | "value") => write(c, (e, a) => e.setAxisTitle(a, axis, null));

  /** Runs a chart action by its id (menu and bar share them); true when the id is a chart action. */
  function run(c: GridChart, id: string, value?: string): boolean {
    if (state().disabled) return id.startsWith("chart-");
    const v = value ?? "";
    if (id === "chart-title-edit" || (id === "chart-title" && v === "edit")) void editTitle(c);
    else if (id === "chart-title-none" || (id === "chart-title" && v === "none")) void removeTitle(c);
    else if (id === "chart-data") void selectData(c);
    else if (id.startsWith("chart-type-") || id === "chart-type") {
      const type = (id === "chart-type" ? v : id.slice("chart-type-".length)) as ChartTypeName;
      if (!CHART_TYPE_NAMES.includes(type)) return true;
      void setType(c, type);
    } else if (id.startsWith("chart-legend-") || id === "chart-legend") {
      const place = (id === "chart-legend" ? v : id.slice("chart-legend-".length)) as ChartLegendPosition | "none";
      if (LEGEND_PLACES.includes(place)) void setLegend(c, place);
    } else if (id.startsWith("chart-axis-") || id === "chart-axis") {
      if (!hasAxes(c.chart)) return true;
      const key = id === "chart-axis" ? v : id.slice("chart-axis-".length);
      const axis = key.startsWith("category") ? "category" : "value";
      if (key.endsWith("-none")) void removeAxisTitle(c, axis);
      else void editAxisTitle(c, axis);
    } else return false;
    return true;
  }

  const typeLabel = (type: ChartTypeName) => o.text(`canvas_chart_type_${type}`);
  const legendLabel = (p: ChartLegendPosition | "none") => o.text(`canvas_chart_legend_${p}`);
  /** The current type and legend of chart `c` (undefined without a summary: nothing is ticked). */
  const typeIs = (c: GridChart, type: ChartTypeName) => (c.chart ? c.chart.type === type : undefined);
  const legendIs = (c: GridChart, p: ChartLegendPosition | "none") => (c.chart ? (c.chart.legend ?? "none") === p : undefined);
  /** Off on a pie or doughnut chart, which has no axes. */
  const axisState = (c: GridChart) => (hasAxes(c.chart) ? {} : { disabled: true, hint: o.text("canvas_chart_axis_tip") });
  const axisEntries = (): Array<{ value: string; label: string; group?: boolean }> => [
    { value: "category", label: `${o.text("canvas_chart_axis_category")}…` },
    { value: "value", label: `${o.text("canvas_chart_axis_value")}…` },
    { value: "category-none", label: o.text("canvas_chart_axis_category_none"), group: true },
    { value: "value-none", label: o.text("canvas_chart_axis_value_none") },
  ];

  const checkedOf = (on: boolean | undefined): Partial<SheetMenuItem> => (on === undefined ? {} : { checked: on });

  /** The chart menu of chart `c` (right-click on it, or Shift+F10 with it selected). */
  function menuItems(c: GridChart): SheetMenuItem[] {
    if (!offered()) return [];
    const item = (id: string, label: string, extra: Partial<SheetMenuItem> = {}): SheetMenuItem => {
      const s = state();
      return { id, label, ...s, ...extra, run: () => void (s.disabled ? undefined : run(c, id)) };
    };
    const sub = (id: string, label: string, icon: string, tip: SheetTextKey, children: SheetMenuItem[]): SheetMenuItem => ({ id, label, icon, ...state(tip), disabled: false, children, run: () => {} });
    return [
      sub("chart-title-menu", o.text("canvas_chart_title_menu"), "mdi:format-title", "canvas_chart_title_tip", [
        item("chart-title-edit", `${o.text("canvas_chart_title_edit")}…`, { icon: "mdi:pencil-outline" }),
        item("chart-title-none", o.text("canvas_chart_none"), { icon: "mdi:close-circle-outline" }),
      ]),
      sub("chart-axis-menu", o.text("canvas_chart_axis_menu"), "mdi:axis-arrow", "canvas_chart_axis_tip", axisEntries().map((e) => item(`chart-axis-${e.value}`, e.label, { ...(e.group ? { separatorBefore: true } : {}), ...(state().disabled ? {} : axisState(c)) }))),
      sub("chart-legend-menu", o.text("canvas_chart_legend_menu"), "mdi:format-list-bulleted-type", "canvas_chart_legend_tip", LEGEND_PLACES.map((p) => item(`chart-legend-${p}`, legendLabel(p), checkedOf(legendIs(c, p))))),
      sub("chart-type-menu", o.text("canvas_chart_type_menu"), "mdi:chart-box-outline", "canvas_chart_type_tip", CHART_TYPE_NAMES.map((type) => item(`chart-type-${type}`, typeLabel(type), { ...(TYPE_ICONS[type] ? { icon: TYPE_ICONS[type] } : {}), ...checkedOf(typeIs(c, type)) }))),
      item("chart-data", `${o.text("canvas_chart_data")}…`, { icon: "mdi:table-edit", ...state("canvas_chart_data_tip") }),
    ];
  }

  /** The chart's controls for the format bar's front while a chart is selected. */
  function barControls(): FormatControl[] {
    const c = chart();
    if (!c || !offered()) return [];
    const s = state();
    const tip = (key: SheetTextKey) => (s.hint ? s.hint : o.text(key));
    const opts = (list: Array<{ value: string; label: string; icon?: string; group?: boolean; active?: boolean; disabled?: boolean }>): FormatOption[] =>
      list.map((x) => ({ value: x.value, label: x.label, ...(x.icon ? { icon: x.icon } : {}), ...(x.group ? { groupStart: true } : {}), ...(x.active ? { active: true } : {}), ...(x.disabled ? { disabled: true } : {}) }));
    const noAxes = !hasAxes(c.chart);
    return [
      { kind: "menu", id: "chart-title", icon: "mdi:format-title", label: `${o.text("canvas_chart_title_menu")} · ${tip("canvas_chart_title_tip")}`, disabled: s.disabled, options: opts([{ value: "edit", label: `${o.text("canvas_chart_title_edit")}…` }, { value: "none", label: o.text("canvas_chart_none") }]) },
      { kind: "menu", id: "chart-axis", icon: "mdi:axis-arrow", label: `${o.text("canvas_chart_axis_menu")} · ${tip("canvas_chart_axis_tip")}`, disabled: s.disabled || noAxes, options: opts(axisEntries()) },
      { kind: "menu", id: "chart-legend", icon: "mdi:format-list-bulleted-type", label: `${o.text("canvas_chart_legend_menu")} · ${tip("canvas_chart_legend_tip")}`, disabled: s.disabled, options: opts(LEGEND_PLACES.map((p) => ({ value: p, label: legendLabel(p), active: legendIs(c, p) }))) },
      { kind: "menu", id: "chart-type", icon: "mdi:chart-box-outline", label: `${o.text("canvas_chart_type_menu")} · ${tip("canvas_chart_type_tip")}`, disabled: s.disabled, options: opts(CHART_TYPE_NAMES.map((type) => ({ value: type, label: typeLabel(type), icon: TYPE_ICONS[type], active: typeIs(c, type) }))) },
      { kind: "button", id: "chart-data", icon: "mdi:table-edit", label: `${o.text("canvas_chart_data")} · ${tip("canvas_chart_data_tip")}`, disabled: s.disabled },
      { kind: "separator", id: "sep-chart" },
    ];
  }

  /** The types of a new chart of the selected cells; none where the host draws no charts. */
  const insertOptions = (): FormatOption[] =>
    o.insert?.offered() ? CHART_TYPE_NAMES.map((type) => ({ value: type, label: typeLabel(type), ...(TYPE_ICONS[type] ? { icon: TYPE_ICONS[type] } : {}) })) : [];

  /** Runs a bar control; true when it was a chart control. */
  function runBar(id: string, value?: string): boolean {
    if (id === "insertChart") {
      const type = CHART_TYPE_NAMES.find((t) => t === value);
      if (type && o.insert?.offered()) void o.insert.add(type);
      return true;
    }
    const c = chart();
    if (!c || !offered() || !id.startsWith("chart-")) return false;
    run(c, id, value);
    return true;
  }

  /** The chart menu for the selected chart (Shift+F10), null when no chart is selected. */
  const selectedMenu = (): SheetMenuItem[] | null => {
    const c = chart();
    return c && offered() ? menuItems(c) : null;
  };

  return { menuItems, selectedMenu, barControls, insertOptions, runBar, run, chart };
}

export type SheetChartTools = ReturnType<typeof useSheetChartTools>;
