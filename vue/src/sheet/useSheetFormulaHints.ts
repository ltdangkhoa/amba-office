/**
 * Function autocomplete and the argument hint while a formula is typed, in the
 * cell editor and in the formula bar (one session, one draft; the field with the focus has the
 * caret). While the list is open, ↑/↓ move in it, Tab or Enter insert `NAME(`, Esc closes it
 * (and keeps editing); the host's key handler asks `onKey` first.
 *
 * The rules live in amba-office-render's headless `createFormulaHintList`; this composable
 * keeps the DOM side (the focused textarea, its caret and box, the document listeners,
 * `nextTick`), mirrors the model's state into Vue refs and derives the list and the hint.
 *
 * Table names are offered with the functions (Tab inserts `Name[`), and inside
 * `Name[` the table's columns (Tab inserts `Col]`). Formulas may name tables of other sheets, so
 * the tables of every sheet shown so far in this file are kept (the shown sheet's are current).
 */
import { computed, nextTick, onBeforeUnmount, shallowRef, watch, type Ref } from "vue";
import {
  argumentHint,
  createFormulaHintList,
  EDIT_SESSION_ATTR,
  hintCompletion,
  hintItems,
  hintListOpen,
  isFormulaDraft,
  type ArgumentHint,
  type HintEntry,
  type HintTable,
  type OfficeLocale,
} from "amba-office-render";
import type { SheetEditor } from "./useSheetEditor";

export function useSheetFormulaHints(o: {
  editor: SheetEditor;
  /** The cell editor's textarea. */
  input: Ref<HTMLTextAreaElement | null>;
  locale: () => OfficeLocale;
  /** The shown sheet, the file (`SheetFileInfo.key`) and its Excel tables (the layout's): the hint list completes them. */
  sheet?: () => string | undefined;
  file?: () => string;
  tables?: () => readonly HintTable[] | null | undefined;
  /** The defined names a formula of the shown sheet can use. */
  names?: () => readonly string[] | null | undefined;
}) {
  const draft = o.editor.draft;

  /** Tables of the sheets shown so far in this file, by sheet; the shown sheet's are read live. */
  const seen = new Map<string, readonly HintTable[]>();
  let seenFile: string | undefined;
  function allTables(): HintTable[] {
    const file = o.file?.();
    if (file !== seenFile) {
      seen.clear();
      seenFile = file;
    }
    const sheet = o.sheet?.() ?? "";
    const shown = o.tables?.() ?? [];
    seen.set(sheet, shown);
    // The shown sheet's first: a table name is unique in a workbook, an older copy is dropped.
    const names = new Set<string>();
    return [shown, ...[...seen].filter(([k]) => k !== sheet).map(([, v]) => v)].flat().filter((t) => !names.has(t.name.toUpperCase()) && !!names.add(t.name.toUpperCase()));
  }
  // Each sheet shown is remembered at once, so its tables are offered from any other sheet.
  if (o.tables) watch(() => [o.file?.(), o.sheet?.(), o.tables?.()], () => void allTables(), { immediate: true });

  function field(): HTMLTextAreaElement | null {
    const a = typeof document !== "undefined" ? document.activeElement : null;
    if (a instanceof HTMLTextAreaElement && a.closest(`[${EDIT_SESSION_ATTR}]`)) return a;
    return o.input.value;
  }

  const model = createFormulaHintList({
    session: { editing: () => o.editor.editing.value, draft: () => draft.value, setDraft: (d) => (draft.value = d) },
    measure: () => {
      const el = field();
      const r = el?.getBoundingClientRect();
      return { caret: el && typeof el.selectionStart === "number" ? el.selectionStart : null, anchor: r ? { left: r.left, top: r.bottom + 2, width: r.width } : null };
    },
    placeCaret: (caret) => {
      void nextTick(() => {
        const el = field();
        el?.focus?.({ preventScroll: true });
        el?.setSelectionRange?.(caret, caret);
        model.syncCaret();
      });
    },
    tables: o.tables ? allTables : undefined,
    names: o.names,
  });
  // The model's state, mirrored: a new object after every change.
  const state = shallowRef(model.state());
  model.onChange((s) => (state.value = s));
  const caret = computed(() => state.value.caret);
  const index = computed({ get: () => state.value.index, set: (i: number) => model.setIndex(i) });
  const anchor = computed(() => state.value.anchor);

  const formula = computed(() => isFormulaDraft(!!o.editor.editing.value, draft.value));
  const completion = computed(() => hintCompletion(formula.value, draft.value, caret.value));
  // Functions, and table names or a table's columns (the model reads the draft and the caret).
  const matches = computed<HintEntry[]>(() => (void caret.value, void completion.value, model.matches()));
  /** The list is shown (not an exact, finished name: `=SUM` still offers SUM, like Excel). */
  const open = computed(() => hintListOpen(matches.value, state.value.dismissed, draft.value));
  const hint = computed<ArgumentHint | null>(() => argumentHint(formula.value, open.value, draft.value, caret.value, o.locale()));
  const items = computed(() => hintItems(matches.value, o.locale()));

  watch(
    () => draft.value,
    () => {
      // Typing: the field has the new text and caret by the time Vue patched.
      void nextTick(model.syncCaret);
    },
    { flush: "sync" },
  );
  watch(matches, () => model.matchesChanged());
  watch(
    () => o.editor.editing.value,
    (e) => {
      model.editingChanged(!!e);
      if (e) void nextTick(model.syncCaret);
    },
  );

  // Caret moves that are not typing: arrows, Home/End, a click.
  const moved = () => model.caretMoved();
  if (typeof document !== "undefined") {
    document.addEventListener("selectionchange", moved);
    document.addEventListener("keyup", moved, true);
    document.addEventListener("pointerup", moved, true);
    onBeforeUnmount(() => {
      document.removeEventListener("selectionchange", moved);
      document.removeEventListener("keyup", moved, true);
      document.removeEventListener("pointerup", moved, true);
    });
  }

  /** Inserts the function at `i` of the list; the caret goes after its `(`. */
  const accept = (i?: number): boolean => model.accept(i);
  /** A key in the cell editor or the formula bar; true when the list used it. */
  const onKey = (e: KeyboardEvent): boolean => model.onKey(e);

  return { open, items, index, hint, anchor, onKey, accept };
}
