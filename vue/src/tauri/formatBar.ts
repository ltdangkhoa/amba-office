/** The formats of the selected cells for the toolbar and the cell menu, and what a press on a format, chart, sort or filter command does. */
import type { SheetTab } from "amba-office-render";
import { useSheetFormat, type SheetShell, type SheetTextKey, type SheetTextParams } from "../sheet";
import { computed } from "vue";
import type { Office } from "./office";
import { sheetWords } from "./sheetWords";

/** Another tool in the toolbar. `runBar` is false for a control that is not its own. */
interface BarTool {
  runBar: (id: string, value?: string) => boolean;
}

export function useFormatBar(
  office: Office,
  shell: SheetShell<SheetTab>,
  [chart, sortFilter]: [chart: BarTool, sortFilter: BarTool],
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void,
) {
  const { locale } = office;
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

  return { format, run, letGo };
}
