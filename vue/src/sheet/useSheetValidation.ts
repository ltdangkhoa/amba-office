/**
 * List validation of the grid: the shown cell's rule (`SheetValidationList` draws its ▾ button and
 * list), the list's keys, and the check of typed values with Excel's alerts: a `stop` rule says OK
 * and goes back to the text, a `warning` asks Continue? Yes / No / Cancel and starts on No, so that
 * Enter pressed twice writes no refused value, `information` offers OK / Cancel and starts on OK. Yes and OK write, No goes back to the text, Cancel and Esc drop it. The alert is not
 * part of the grid's component, so it still comes for a text whose grid was closed meanwhile.
 *
 * Make it from the shell, then hand it to `attach`:
 *
 *     const validation = useSheetValidation(shell);
 *     shell.attach({ keys: { validation }, validate: validation.allows });
 *
 * The rules are `amba-office-render`'s `createListValidation`; the host answers
 * `readValidationList` and `listAccepts` of its `SheetEditTransport` for lists, `readCellRule` and `cellAllows` for the
 * other kinds and for input messages. Without them no cell has a rule.
 */
import { computed, getCurrentInstance, shallowRef, watch } from "vue";
import { createListValidation, editorPickWrite, inputOf, type ListConfirm, type ListConfirmAnswer, type ListValidationTransport, wholeCalls } from "amba-office-render";
import { askConfirm } from "../grid-controls";
import { fileMark } from "./useSheetStructure";
import type { SheetShell } from "./useSheetShell";

type ValidationShell = Pick<SheetShell, "host" | "grid" | "sel" | "editor" | "currentSheet" | "showNotice">;

export function useSheetValidation(shell: ValidationShell) {
  const { host, grid, sel, editor } = shell;
  const app = getCurrentInstance()?.appContext;
  const sheetName = () => shell.currentSheet.value?.name;
  const fileVersion = () => grid.layout.value?.fileVersion;

  async function ask(a: ListConfirm): Promise<ListConfirmAnswer> {
    const title = a.title ?? host.text("canvas_validation_title");
    if (a.style === "stop") {
      await askConfirm({ kind: "alert", title, message: a.message, confirmLabel: host.text("confirm_dialog_ok") }, app);
      return "retry";
    }
    const cancelLabel = host.text("btn_cancel");
    if (a.style === "information") {
      const answer = await askConfirm({ kind: "confirm", title, message: a.message, confirmLabel: host.text("confirm_dialog_ok"), cancelLabel }, app);
      return answer === "confirm" ? "ok" : "cancel";
    }
    const message = `${a.message}\n${host.text("canvas_validation_continue")}`;
    const answer = await askConfirm({ kind: "confirm", title, message, confirmLabel: host.text("canvas_validation_yes"), noLabel: host.text("canvas_validation_no"), cancelLabel, start: "no" }, app);
    return answer === "confirm" ? "yes" : answer;
  }

  const core = createListValidation({
    // The calls are read when they are made: a host may offer them for some formats only.
    transport: wholeCalls<ListValidationTransport>({
      readValidationList: async (...at) => (await host.edit.readValidationList?.(...at)) ?? null,
      listAccepts: async (...at) => (await host.edit.listAccepts?.(...at)) ?? null,
      readCellRule: async (...at) => (await host.edit.readCellRule?.(...at)) ?? null,
      cellAllows: async (...at) => (await host.edit.cellAllows?.(...at)) ?? null,
    }),
    hasFile: () => host.file.has(),
    fileMark: fileMark(host.file, editor),
    cellsMoved: (sheet) => editor.cellsMoved?.(sheet) ?? 0,
    sheetName,
    fileVersion,
    active: () => sel.active.value,
    editable: () => editor.editable.value,
    currentText: () => inputOf(grid.cellAt(sel.active.value.row, sel.active.value.col)),
    // Typed through the cell: the same edit (busy state, version, undo) as typing.
    write: editorPickWrite({ open: (v) => editor.open(v), commit: (m) => editor.commit(m ?? null) }, (k) => shell.showNotice(host.text(k), "warn", 4000)),
    locale: () => host.locale(),
    notify: (text, tone) => shell.showNotice(text, tone, 5000),
    defaultMessage: (list) => host.text(list ? "canvas_validation_default" : "canvas_validation_refused"),
    confirm: ask,
    noList: (e) => void (editor.editing.value || sel.handleKey(e as KeyboardEvent)),
  });
  // The core's state, mirrored: a new object after every change.
  const state = shallowRef(core.state());
  core.onChange((s) => (state.value = s));

  /** The rule of the selected cell (null: none, or not read yet). */
  const rule = computed(() => state.value.rule);
  /** The input message of the selected cell. */
  const message = computed(() => state.value.message);
  const open = computed(() => state.value.open);
  /** The highlighted item; the list's hover writes it. */
  const index = computed({ get: () => state.value.index, set: (i: number) => core.setIndex(i) });
  // A rule with its arrow hidden is checked but offers no ▾ or list.
  const hasList = computed(() => !!rule.value && !rule.value.arrowHidden && rule.value.items.length > 0);

  // One source per value: a getter returning a new array would fire on any re-run and close an
  // open list under the user's keys.
  watch([() => sel.active.value.row, () => sel.active.value.col, sheetName, fileVersion, () => editor.editable.value, () => host.file.key()], () => void core.refresh(), { immediate: true });

  const { toggle, show, close, pick, move, allows, follow } = core;
  /** Keys of the grid while the list could be involved; true when handled. */
  const handleKey = (e: KeyboardEvent): boolean => core.handleKey(e);
  return { rule, hasList, message, open, index, toggle, show, close, pick, move, handleKey, allows, follow };
}

export type SheetValidation = ReturnType<typeof useSheetValidation>;
