/**
 * The sheet editor of one file: `shellPort` answers what `useSheetShell` asks about one
 * open file, and `useTyping` sees to it that nothing typed is lost when a save fails or the file
 * closes.
 */
import { cellA1, rememberCopy, type CellWaiting, type SheetTab } from "amba-office-render";
import { groupCellMenu } from "../context-menu";
import { cellMenuLabels, type SheetCellActions, type SheetEditTransport, type SheetMenuRequest, type SheetShell, type SheetShellPort, type SheetTextKey, type SheetTextParams } from "../sheet";
import { computed, ref, watch } from "vue";
import { commands } from "./commands";
import { editTransport } from "./editTransport";
import { elsewhereText, noteFailure, noteWritten } from "./elsewhere";
import { gridPort, zoomStore } from "./gridPort";
import type { Office } from "./office";
import { isReadOnly, type Closing, type OpenFile, type Waiting } from "./openFile";
import { sheetWords } from "./sheetWords";
import type { Words } from "./words";

type Kind = Pick<OpenFile, "format" | "readOnly">;

/**
 * Whether the editor's "Save a copy" makes an `.xlsx`. A file the disk protects gets a copy of its own
 * type instead, which can be edited; so does a text file.
 */
const copiesAsXlsx = ({ format, readOnly }: Kind) => readOnly !== "disk" && ["xls", "xlsb", "ods"].includes(format);

/** The text of `key` for `file`. */
export function editorText({ file, t, texts }: Pick<Words, "t" | "texts"> & { file: Kind }, key: SheetTextKey, params?: SheetTextParams): string {
  if (!copiesAsXlsx(file)) {
    if (key === "canvas_legacy_save_as") return t(file.readOnly === "format" ? "save_copy" : "save_copy_to_edit");
    if (key === "canvas_legacy_tip") return t(file.readOnly === "format" ? "read_only_format_tip" : "read_only_disk_tip");
  }
  return sheetWords({ texts })(key, params);
}

export function shellPort(o: {
  office: Office;
  /** The sheet to read is known. Until then the grid has nothing to read. */
  ready: () => boolean;
  /** The name of the sheet at this place of the tab bar. */
  sheetName: (index: number) => string | undefined;
  /** The file is being cleaned: nothing else is written meanwhile. */
  cleaning: () => boolean;
  /** Shows a menu of the grid or of the sheet tabs. */
  onMenu: (menu: SheetMenuRequest) => void;
}): SheetShellPort {
  const { office } = o;
  const { file, locale, dark } = office;
  const sheetT = sheetWords(office);
  const grid = gridPort(office);
  const sheetless = () => file.format === "csv" || file.format === "tsv";
  return {
    grid: { ...grid, source: () => (o.ready() ? grid.source() : null) },
    zoom: zoomStore(file, office.settings),
    file: {
      key: () => file.id,
      has: () => true,
      editableFormat: () => file.readOnly === null,
      sheetsEditable: () => !isReadOnly(file),
      sheetless,
      binaryExt: () => (file.viewOnly ? null : file.format === "xls" ? ".xls" : file.format === "xlsb" ? ".xlsb" : null),
      name: () => file.name,
    },
    edit: editTransport(office),
    search: {
      find: (sheet, query, locale, page) => commands.find(file.id, sheet, query, locale, page),
      cancel: commands.findCancel,
    },
    ownCopy: {
      remember: (copy) => rememberCopy(copy && { ...copy, projectId: "", filePath: file.id }),
      isSameFile: (copy) => copy.filePath === file.id,
    },
    region: (sheet, row, col) => (sheetless() ? Promise.resolve(null) : commands.region(file.id, sheet, { row, col })),
    // The pane stays mounted while its file is open, so the sheet needs no other memory.
    activeSheet: { load: () => null, save: () => {} },
    text: (key, params) => elsewhereText(office, key) ?? editorText(office, key, params),
    refusalText: () => null,
    locale: () => locale.value,
    mac: /mac/i.test(navigator.platform),
    dark: () => dark.value,
    placeKey: (place) => JSON.stringify(place),
    lockShownElsewhere: () => !file.viewOnly,
    toolbar: () => office.toolbar("sheet"),
    // Unknown until the sheets are: the change makes the grid read the sheet, whichever list came first.
    fileVersion: () => (o.ready() ? (file.outside ?? "first") : undefined),
    // One person, one app: nobody else writes through it.
    busy: () => !!office.debug?.held?.(file.id) || o.cleaning(),
    locked: () => file.viewOnly,
    // A file that is only to be looked at offers no copy to edit.
    readOnlyFormat: () => file.readOnly !== null && !file.viewOnly,
    placeChanged: () => {},
    openMenu: (menu) => void (menu.items?.length && o.onMenu(menu)),
    groupMenu: (items) => groupCellMenu(items, cellMenuLabels((key) => sheetT(key))),
    cellEdited: () => {},
    // The grid shows the reason itself.
    openFailed: () => {},
    saveCopy({ sheet, row, col }) {
      const name = o.sheetName(sheet);
      void (copiesAsXlsx(file) ? office.copyAsXlsx(name === undefined ? undefined : { sheet: name, row, col }) : office.saveCopy());
    },
  };
}

/** How long a check of a typed text may keep a closing window waiting: less than the app waits for the page. */
const CHECK_WAIT = 2000;

const later = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

/** The calls that write nothing. Every other one is a write, so one that is new is counted without a word here. */
export const READS: Partial<Record<keyof SheetEditTransport, true>> = {
  listAccepts: true,
  listPivots: true,
  numberCheck: true,
  pivotPanel: true,
  planSort: true,
  previewFill: true,
  previewNumberFormat: true,
  previewSheetDelete: true,
  printLayout: true,
  printPage: true,
  readCellFormat: true,
  readFilters: true,
  readFilterValues: true,
  readNotes: true,
  readSelectionStats: true,
  readSpills: true,
  readValidationList: true,
  replaceFind: true,
  sheetTabs: true,
  tidyInfo: true,
};

/**
 * Sees to it that nothing typed into one editor is lost. The port's `edit` goes through
 * `watchWrites`, the shell to `guard` once it and its tools are made. The editor itself writes quick commits one
 * after the other and keeps a text that was not saved.
 */
export function useTyping(office: Office) {
  const { file, say, t } = office;
  let shell!: SheetShell<SheetTab>;
  /** Failed writes so far, for `finish`. */
  let failures = 0;
  /** A width or height waits for another write, or for the cells it is made to fit. */
  let resizing = () => false;
  /** A change of a pivot's fields is written after a short pause. */
  let pivotWaits = () => false;
  /** Writes that have not ended. */
  let running = 0;
  /** A text that was not saved is back in its cell, or waits for it. */
  const unsaved = ref(false);
  /** The notice that says so of a change this kind of file cannot hold. */
  const refusal = ref<string | null>(null);
  /** The notice shown is such a refusal: the .xlsx copy is offered beside it. */
  const refusedShown = computed(() => shell.refusedShown.value || (refusal.value !== null && shell.notice.value === refusal.value));

  /** What is typed in the boxes of notes and links and not saved. */
  let boxes: () => CellWaiting[] = () => [];
  const textIn = ({ typed }: CellWaiting) => [typed.text, typed.reply, typed.address].filter((s) => s?.trim()).join("\n");
  const placeIn = (b: CellWaiting) => `${b.sheet}!${cellA1(b.row, b.col)}`;
  /** The first of them, for `onFinish`. */
  function waits(): Waiting {
    const box = boxes().find(textIn);
    return box ? { value: textIn(box), place: placeIn(box) } : null;
  }

  const saving = () => running > 0 || shell.editor.saving.value || shell.paste.pasting.value;
  /** Something typed or pasted is not in the file yet: it is written, or its check (`validate`) runs. */
  const writing = () => resizing() || pivotWaits() || shell.editor.checking.value || shell.editor.commits.value > 0 || saving();

  /** `edit` with every write counted, and every failed one: all its calls but the `READS`. */
  function watchWrites(edit: SheetEditTransport): SheetEditTransport {
    const counted =
      <A extends unknown[], T>(write: (...args: A) => Promise<T>) =>
      (...args: A): Promise<T> => {
        const done = write(...args);
        office.writing(done);
        running++;
        done.then(
          (answer) => (running--, noteWritten(office, answer)),
          (e: unknown) => (running--, failures++, noteFailure(file, e)),
        );
        return done;
      };
    const calls = Object.entries(edit).map(([name, call]) => [name, typeof call === "function" && !(name in READS) ? counted(call as () => Promise<unknown>) : call]);
    return Object.fromEntries(calls) as SheetEditTransport;
  }

  /** Shows the sheet of a text that was not saved: the editor then opens its cell. */
  function showKept() {
    const { editor, tabs, activeSheetIndex } = shell;
    if (editor.editing.value) return;
    // One that waits to be asked for leaves the person on the sheet they went to (`SheetKeptBar`).
    const text = editor.kept.value.find((k) => !k.waits || !tabs.names.value.includes(k.sheet));
    if (!text) return;
    const at = tabs.names.value.indexOf(text.sheet);
    if (at >= 0) return void (activeSheetIndex.value = at);
    // The sheet is gone: its texts are shown a last time.
    const lost = editor.kept.value.filter((k) => k.sheet === text.sheet);
    say("text_dropped", { value: lost.map((k) => k.value).join(" · "), place: lost.map((k) => `${k.sheet}!${cellA1(k.row, k.col)}`).join(", ") }, true);
    editor.dropKept(text.sheet);
  }

  function guard(s: SheetShell<SheetTab>, tools: { resize: { pending: () => boolean }; pivots: { waits: () => boolean }; cells: Pick<SheetCellActions, "waitingNow" | "onLost"> }) {
    shell = s;
    resizing = tools.resize.pending;
    pivotWaits = tools.pivots.waits;
    boxes = tools.cells.waitingNow;
    // Its cell or its note is another one now, so no box can save it any more.
    tools.cells.onLost((lost) => {
      const left = lost.filter(textIn);
      if (left.length) say("text_dropped", { value: left.map(textIn).join(" · "), place: left.map(placeIn).join(", ") }, true);
    });
    const { editor } = s;
    watch([editor.kept, editor.editing], showKept);
    watch(
      () => !!editor.editing.value?.kept,
      (back) => {
        if (!back) return;
        const reason = s.notice.value;
        const refused = s.refusedShown.value;
        s.showNotice(reason ? `${reason}\n${t("still_open")}` : t("still_open"), "warn", 12_000);
        refusal.value = refused ? s.notice.value : null;
      },
    );
    watch(
      () => !!editor.editing.value?.kept || editor.kept.value.length > 0,
      (on) => (unsaved.value = on),
      { flush: "sync" },
    );
  }

  /** A paste during a write would do nothing: says so. The clipboard keeps its content. */
  function onPaste(e: ClipboardEvent | KeyboardEvent) {
    if (e instanceof KeyboardEvent && (e.key.toLowerCase() !== "v" || !(e.metaKey || e.ctrlKey) || e.altKey)) return;
    if (!writing() || shell.editor.editing.value || !(e.target instanceof Node) || !shell.scroller.value?.contains(e.target)) return;
    e.preventDefault();
    e.stopPropagation();
    shell.showNotice(sheetWords(office)("canvas_edit_busy_notice"), "warn", 4000);
  }

  // ─── Before the file closes ───
  /**
   * Waits until nothing is on its way to the file. False when the window is closing and a check
   * takes long or asks the person: the app takes a page that says nothing for a stuck one.
   */
  async function idle(closing?: Closing): Promise<boolean> {
    do {
      await later(10);
      if (!closing) continue;
      if (saving()) closing.since = performance.now();
      else if (writing() && performance.now() - closing.since > CHECK_WAIT) return false;
    } while (writing());
    return true;
  }

  /**
   * Saves the open cell as Enter does. False when a change could not be saved: its text is kept,
   * and only Enter writes it (another program may have moved its cell). `closing`: the window closes. `copy`: only a copy is made.
   */
  async function finish(closing?: Closing, copy = false): Promise<boolean> {
    const before = failures;
    const checked = shell.editor.checking.value;
    if (!(await idle(closing))) return false;
    const { editing } = shell.editor;
    // The copy also takes in what is being typed while another text waits.
    if (editing.value && (!unsaved.value || (copy && !editing.value.kept))) {
      // Its check has just refused it, and the person went back to the text.
      if (checked) return false;
      void shell.editor.commit(null);
      if (!(await idle(closing))) return false;
    }
    // The copy is made from the file, and a text that waits stays here, also one just refused by this kind of file.
    if (copy && unsaved.value && (!editing.value || editing.value.kept)) return failures === before || refusedShown.value;
    // What still waits is shown in its cell: the file stays open for it.
    if (unsaved.value && !shell.editor.editing.value) await shell.kept.back();
    return failures === before && !unsaved.value && !shell.editor.editing.value;
  }

  return { watchWrites, guard, onPaste, finish, waits, unsaved, refusedShown };
}
