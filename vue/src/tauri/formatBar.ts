/** The bar over the grid: undo, redo, zoom, the selected chart, the formats of the selected cells, sort and filter. */
import type { SheetTab } from "amba-office-render";
import { modKey, type FormatControl } from "..";
import { useSheetFormat, type SheetShell, type SheetTextKey, type SheetTextParams } from "../sheet";
import { computed } from "vue";
import type { Office } from "./office";
import { sheetWords } from "./sheetWords";

/** Controls of another tool in the bar. `runBar` is false for a control that is not its own. */
interface BarTool {
  barControls: () => FormatControl[];
  runBar: (id: string, value?: string) => boolean;
}

export function useFormatBar(
  office: Office,
  shell: SheetShell<SheetTab>,
  [chart, sortFilter]: [chart: BarTool, sortFilter: BarTool],
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void,
) {
  const { locale, t } = office;
  const { editor, grid, sel } = shell;
  /** A write is on its way. A format waits for none, so it says why nothing happens. */
  const busy = computed(() => editor.saving.value || editor.commits.value > 0);

  const format = useSheetFormat({
    editor: { ...editor, readOnly: computed(() => editor.readOnly.value || busy.value) },
    edit: shell.host.edit,
    file: shell.host.file,
    sheetName: () => shell.currentSheet.value?.name,
    locale: () => locale.value,
    active: () => sel.active.value,
    // At their full extent: whole rows and columns are written as such.
    selection: () => sel.range.value,
    selections: () => sel.ranges.value,
    fileVersion: () => grid.layout.value?.fileVersion,
    text: sheetWords(office),
    notify,
  });

  const controls = computed<FormatControl[]>(() => {
    const zoom: FormatControl = { kind: "custom", id: "zoom", label: t("zoom") };
    if (!format.visible.value) return [zoom];
    const formats = [...format.controls.value];
    const styles = formats.findIndex((c) => c.id === "sep-styles");
    // `disabled` below holds for these too, and `run` says why nothing happens during a write.
    formats.splice(styles < 0 ? formats.length : styles, 0, ...sortFilter.barControls().map((c) => ({ ...c, disabled: false })));
    const mod = modKey();
    return [
      { kind: "button", id: "undo", icon: "mdi:undo", label: t("undo"), shortcut: `${mod}Z`, disabled: !editor.undoStack.value.length },
      { kind: "button", id: "redo", icon: "mdi:redo", label: t("redo"), shortcut: mod === "⌘" ? "⇧⌘Z" : "Ctrl+Y", disabled: !editor.redoStack.value.length },
      { kind: "separator", id: "sep-history" },
      zoom,
      { kind: "separator", id: "sep-zoom" },
      ...chart.barControls(),
      ...formats,
    ];
  });
  /** Not while a write runs: the bar would flicker with each one. */
  const disabled = computed(() => !format.visible.value || editor.readOnly.value || !!editor.editing.value);

  function run(id: string, value?: string) {
    if (id === "undo") return void editor.undo();
    if (id === "redo") return void editor.redo();
    // The painter can be let go at any time.
    if (busy.value && !(id === "painter" && format.painter.value)) return notify("canvas_edit_busy_notice");
    if (!chart.runBar(id, value) && !sortFilter.runBar(id, value)) void format.run(id, value);
  }

  /** Lets the painter go: it would take the next press in another file for its own. */
  function letGo() {
    if (format.painter.value) void format.run("painter");
  }

  return { format, controls, disabled, run, letGo };
}
