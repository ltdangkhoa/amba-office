/**
 * The canvas grid's keyboard, in the order the grid's parts get a key: list validation, the
 * context menu, sort/filter, copy, find, zoom, replace, row/column edits, the formula-view
 * toggle, the cell editor's grid keys and last the selection's own movement keys.
 *
 * `inField`: the key went to the editor's empty field, which has the focus while no cell is edited.
 * What an input method composes is not looked at, and a key that types text is left to the field
 * once no tool took it: cancelling it would keep the first letter from the input method.
 */
import type { Ref } from "vue";
import type { SheetEditor } from "./useSheetEditor";
import type { useSheetSelection } from "./useSheetSelection";
import { isReplaceKey, standbyKey } from "amba-office-render";

type Handles = { handleKey: (e: KeyboardEvent) => boolean };

export function useSheetKeys(o: {
  /** A file the grid only shows (`useSheetEditGuard`): edit keys show its prompt instead. */
  legacy?: Handles;
  validation: Handles;
  /** Shift+F11 inserts a sheet before the active one (Excel). */
  sheetTabs?: Handles;
  ports: { handleMenuKey: (e: KeyboardEvent) => boolean; copy: (values: boolean) => unknown; cutSelection: () => unknown };
  sortFilter: Handles;
  /** F9 (`useSheetCalculate`). */
  calculate?: Handles;
  /** ⌃9 and ⌃0 (`useSheetHideLines`), before the zoom's Ctrl+0. */
  hideLines?: Handles;
  zoom: Handles;
  editOps: Handles;
  /** Delete on cells a formula spilled into is refused. */
  spill?: Handles;
  cellActions: Handles;
  /** Absent: ⌘F is the host's. */
  find?: { open: (text?: string) => void };
  replace: { show: () => void };
  editor: SheetEditor;
  sel: ReturnType<typeof useSheetSelection>;
  showFormulas: Ref<boolean>;
  /** The selected picture, shape or chart: Delete removes it, Esc lets it go. */
  drawings?: Handles;
  /** Tab goes to the page's next control, as nothing is typed here (a viewer). */
  tabLeaves?: boolean;
}) {
  const { sel, editor } = o;

  /** Ctrl+C: the displayed values as TSV. */
  function copySelection() {
    return o.ports.copy(false);
  }

  function onKeyDown(e: KeyboardEvent, inField = false) {
    const kind = inField ? standbyKey(e) : "key";
    if (kind === "composing" || (o.tabLeaves && e.key === "Tab")) return;
    if (o.validation.handleKey(e)) {
      e.preventDefault();
      return;
    }
    if (o.ports.handleMenuKey(e)) return;
    if (o.sortFilter.handleKey(e)) return;
    if (o.calculate?.handleKey(e)) return;
    if (o.legacy?.handleKey(e)) return;
    if (o.drawings?.handleKey(e)) {
      e.preventDefault();
      return;
    }
    const mod = e.ctrlKey || e.metaKey;
    if (mod && e.key.toLowerCase() === "c") {
      e.preventDefault();
      void copySelection();
      return;
    }
    if (mod && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "x") {
      e.preventDefault();
      void o.ports.cutSelection();
      return;
    }
    if (o.find && mod && !e.altKey && e.key.toLowerCase() === "f") {
      e.preventDefault();
      o.find.open();
      return;
    }
    if (o.hideLines?.handleKey(e) || o.zoom.handleKey(e)) {
      e.preventDefault();
      return;
    }
    if (isReplaceKey(e) && editor.editable.value) {
      e.preventDefault();
      o.replace.show();
      return;
    }
    if (o.spill?.handleKey(e)) return;
    if (o.cellActions.handleKey(e)) return;
    if (o.editOps.handleKey(e)) return;
    if (o.sheetTabs?.handleKey(e)) {
      e.preventDefault();
      return;
    }
    if (mod && (e.key === "`" || e.key === "~")) {
      e.preventDefault();
      o.showFormulas.value = !o.showFormulas.value;
      return;
    }
    // ⇧Space selects the row, not a space typed into the cell.
    if (e.key === " " && e.shiftKey && !mod && !e.altKey && sel.handleKey(e)) {
      e.preventDefault();
      return;
    }
    if (kind === "text") return;
    if (editor.handleGridKey(e)) {
      e.preventDefault();
      return;
    }
    if (e.key === "Escape") {
      // Collapse a range; the preview clears a ref highlight on the same key.
      if (sel.isRange.value) sel.select(sel.active.value.row, sel.active.value.col, false, false);
      return;
    }
    if (sel.handleKey(e)) e.preventDefault();
  }

  return { onKeyDown, copySelection };
}
