/**
 * A workbook that is calculated by hand (`calcMode="manual"`): an edit calculates only what is typed, and
 * the other formulas keep their values until the person asks for them, with F9 or the button in the footer.
 * The calculation is an undo step of its own: the edits before it can only be undone in the file they made.
 */
import { computed, onScopeDispose, ref, watch } from "vue";
import type { SheetEditTransport } from "./sheetEditPorts";
import type { SheetEditor } from "./useSheetEditor";

/** How long F9 waits for the text typed before it to be saved and shown. */
const WAIT_MS = 10_000;

export function useSheetCalculate(o: {
  edit: Pick<SheetEditTransport, "calculate" | "revertOwnerEdit">;
  editor: Pick<SheetEditor, "editable" | "readOnly" | "saving" | "commits" | "checking" | "editing" | "commit" | "send" | "record" | "baseVersion">;
  sheetName: () => string | undefined;
  /** Of the shown layout: its version, and whether formulas may show an old value. */
  fileVersion: () => string | undefined;
  valuesWait: () => boolean;
}) {
  const { editor } = o;
  const running = ref(false);
  /** Formulas may show an old value. */
  const waits = computed(o.valuesWait);
  const offered = computed(() => !!o.edit.calculate && editor.editable.value && !editor.readOnly.value);

  /** Asked for while a write runs, or before the grid shows it: only then is it known whether values wait. */
  const asked = ref(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  const settled = () => !editor.checking.value && !editor.saving.value && !editor.commits.value && o.fileVersion() === (editor.baseVersion() ?? o.fileVersion());
  function end() {
    asked.value = false;
    clearTimeout(timer);
  }
  onScopeDispose(end);
  async function go() {
    if (!asked.value || !settled()) return;
    end();
    if (!waits.value || !offered.value || running.value) return;
    running.value = true;
    const sheet = o.sheetName() ?? "";
    const send = () => editor.send((base) => o.edit.calculate!(base));
    try {
      let revision = (await send())?.revisionId;
      if (!revision) return;
      editor.record({
        sheet,
        cells: [],
        wide: true,
        changes: "all",
        replay: async (side) => {
          const id = revision;
          if (side === "before") return !!(id && (await editor.send((base) => o.edit.revertOwnerEdit(id, base))));
          const again = await send();
          if (again) revision = again.revisionId;
          return !!again;
        },
      });
    } finally {
      running.value = false;
    }
  }
  watch(() => asked.value && settled(), (on) => on && void go(), { flush: "post" });

  function calculate(): void {
    if (!offered.value || running.value) return;
    // The button, while a cell is open: its text counts.
    if (editor.editing.value && !editor.checking.value) void editor.commit();
    clearTimeout(timer);
    timer = setTimeout(end, WAIT_MS);
    asked.value = true;
    void go();
  }

  function handleKey(e: KeyboardEvent): boolean {
    if (e.key !== "F9" || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey || !offered.value) return false;
    e.preventDefault();
    calculate();
    return true;
  }

  return { waits, offered, running, calculate, handleKey };
}
