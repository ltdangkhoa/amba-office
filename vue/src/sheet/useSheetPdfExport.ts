/**
 * Export to PDF: the state of the page setup dialog (`SheetPdfDialog`), its live preview and the export.
 *
 * - Opening reads the page setup of the sheet shown for the starting choices; only the controls the
 *   person touches become overrides.
 * - Every change plans the job again after a short pause: the page count, then the shown page as a
 *   display list. Only that page is painted, so a workbook of 100 pages previews as fast as a short
 *   one. Late answers are dropped.
 * - The export writes the PDF where the host decides. With "save to file" the setup is first written
 *   into the workbook as one owner edit with one undo step; without it the file is never touched.
 * - The dialog is about the sheet and the file it was opened on. Another sheet shown meanwhile changes
 *   nothing; another file closes it. When someone else changed the file, "save to file" is refused once
 *   with `canvas_edit_conflict` and the preview is read again.
 *
 * Without the host's `printLayout`, `printPage` and `exportPdf` there is no entry and no dialog;
 * without `savePageSetup` no "save to file".
 */
import { computed, onScopeDispose, reactive, ref, shallowRef, watch } from "vue";
import { decodeDisplayList, placeHolds, writePlace, type CellRect, type DisplayList, type WritePlace, type OfficeLocale } from "amba-office-render";
import type { SheetEditTransport, SheetFileInfo, SheetMenuItem, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import { areaOf, choicesOf, overridesOf, rowsOf, sheetsOf, type ChoiceKey, type PdfChoices, type SheetsMode } from "./sheetPdfChoices";
import type { SheetPdfFile, SheetPrintLayout } from "./sheetPdfPorts";
import { fileMark, type SheetStructureEditor } from "./useSheetStructure";

/** Pause of the preview after a change, ms. */
export const PREVIEW_DEBOUNCE_MS = 250;

export interface SheetPdfExportOptions {
  editor: Pick<SheetStructureEditor, "send" | "record" | "editable" | "readOnly" | "outsideChanges">;
  /** The host's reads and writes of the shown file. */
  edit: Pick<SheetEditTransport, "printLayout" | "printPage" | "exportPdf" | "savePageSetup" | "revertOwnerEdit">;
  /** The name's extension says whether the file can be exported this way and keep a page setup. */
  file: Pick<SheetFileInfo, "has" | "key" | "name">;
  sheetName: () => string | undefined;
  /** The selection inside the used range: a print area and title rows are taken from it. */
  selection: () => CellRect;
  locale: () => OfficeLocale;
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void;
  /** The PDF is written and the dialog closed. Not called when the host gave no path. */
  onExported: (path: string, missingScripts: string[]) => void;
  /** The text of a refusal, shown in the dialog. Default: the host's own message. */
  errorText?: (e: unknown) => string;
}

/** The message of a refusal (`{ message }`), an Error or anything else. */
function messageOf(e: unknown): string {
  if (e && typeof e === "object" && typeof (e as { message?: unknown }).message === "string") return (e as { message: string }).message;
  return String(e);
}

export function useSheetPdfExport(o: SheetPdfExportOptions) {
  const errorText = o.errorText ?? messageOf;
  const place = { sheetName: o.sheetName, fileMark: fileMark(o.file, o.editor) };

  const open = ref(false);
  /** Where the open dialog was asked for, and the selection then. */
  const at = shallowRef<WritePlace>({ sheet: undefined, mark: undefined });
  let selected: CellRect | null = null;
  const mode = ref<SheetsMode>("current");
  const chosen = ref<string[]>([]);
  const choices = reactive<PdfChoices>({ orientation: "portrait", paper: "a4", fit: "actual", scale: 100, margins: "normal", gridLines: false, headings: false, printArea: null, titleRows: null });
  const touched = reactive(new Set<ChoiceKey>());
  const saveToFile = ref(false);
  const layout = shallowRef<SheetPrintLayout | null>(null);
  const page = ref(0);
  const pageList = shallowRef<DisplayList | null>(null);
  const loading = ref(false);
  const exporting = ref(false);
  const error = ref<string | null>(null);
  /** The file's own print area and title rows of the sheet, for the labels. */
  const fileArea = ref("");
  const fileTitles = ref("");

  /** The host has the calls, and prints a file of this name. */
  const offered = () => !!o.edit.printLayout && !!o.edit.printPage && !!o.edit.exportPdf && o.file.has() && /\.(xlsx|xlsm|xltx|xltm)$/i.test(o.file.name());
  /** Print area and title rows apply to the dialog's sheet only. */
  const currentOnly = computed(() => mode.value === "current" || (mode.value === "chosen" && chosen.value.length === 1 && chosen.value[0] === at.value.sheet));
  const canSave = computed(() => !!o.edit.savePageSetup && o.editor.editable.value && !o.editor.readOnly.value && /\.(xlsx|xlsm)$/i.test(o.file.name()));
  const job = () => sheetsOf(mode.value, at.value.sheet ?? "", chosen.value);
  const overrides = () => {
    const ov = overridesOf(choices, touched);
    if (!currentOnly.value) {
      delete ov.printArea;
      delete ov.titleRows;
    }
    return ov;
  };
  const pageSize = computed(() => {
    const l = layout.value;
    if (!l) return null;
    let first = 0;
    for (const s of l.sheets) {
      if (page.value < first + s.pages) return { width: s.width, height: s.height, sheet: s.name };
      first += s.pages;
    }
    return null;
  });

  let seq = 0;
  let shows = 0;
  let timer: ReturnType<typeof setTimeout> | null = null;
  function stop() {
    if (timer) clearTimeout(timer);
    timer = null;
  }

  async function loadPage(n: number, mine: number) {
    if (!offered()) return;
    try {
      const bytes = await o.edit.printPage!(job(), overrides(), o.locale(), n);
      if (mine === seq) pageList.value = decodeDisplayList(bytes);
    } catch (e) {
      if (mine === seq) error.value = errorText(e);
    }
  }

  /** Plans the job again and paints the shown page. */
  async function refresh() {
    timer = null;
    if (!offered() || !open.value) return;
    const mine = ++seq;
    loading.value = true;
    error.value = null;
    try {
      const l = await o.edit.printLayout!(job(), overrides(), o.locale());
      if (mine !== seq) return;
      layout.value = l;
      page.value = Math.min(page.value, Math.max(0, l.total - 1));
      pageList.value = null;
      if (l.total > 0) await loadPage(page.value, mine);
    } catch (e) {
      if (mine === seq) {
        layout.value = null;
        error.value = errorText(e);
      }
    } finally {
      if (mine === seq) loading.value = false;
    }
  }

  function schedule() {
    stop();
    timer = setTimeout(() => void refresh(), PREVIEW_DEBOUNCE_MS);
  }

  /** A control changed: it becomes an override, and the preview follows. */
  function set<K extends ChoiceKey>(key: K, value: PdfChoices[K]) {
    choices[key] = value;
    touched.add(key);
    schedule();
  }

  function setMode(m: SheetsMode, names?: string[]) {
    mode.value = m;
    if (names) chosen.value = names;
    schedule();
  }

  async function show() {
    const sheet = o.sheetName();
    if (!offered() || !sheet) return;
    const mine = ++shows;
    at.value = writePlace(place);
    selected = o.selection();
    open.value = true;
    mode.value = "current";
    chosen.value = [sheet];
    touched.clear();
    saveToFile.value = false;
    page.value = 0;
    layout.value = null;
    pageList.value = null;
    try {
      const l = await o.edit.printLayout!({ kind: "named", names: [sheet] }, undefined, o.locale());
      if (mine !== shows) return;
      const s = l.sheets[0];
      if (s) {
        Object.assign(choices, choicesOf(s.setup));
        fileArea.value = s.printArea;
        fileTitles.value = s.titleRows;
      }
    } catch {
      // The preview below reports the error.
    }
    if (mine === shows) await refresh();
  }

  function close() {
    open.value = false;
    seq++;
    shows++;
    pageList.value = null;
    stop();
  }
  watch(
    () => o.file.key(),
    () => open.value && close(),
  );
  onScopeDispose(stop);

  function go(n: number) {
    const total = layout.value?.total ?? 0;
    const to = Math.max(0, Math.min(total - 1, n));
    if (to === page.value || !total) return;
    page.value = to;
    pageList.value = null;
    void loadPage(to, seq);
  }

  /** The selection of the dialog's sheet, also while another one is shown. */
  const selection = () => (selected && o.sheetName() !== at.value.sheet ? selected : o.selection());
  const areaFromSelection = () => set("printArea", areaOf(selection()));
  const titlesFromSelection = () => set("titleRows", rowsOf(selection()));

  /** Writes the setup into the workbook as one owner edit with its undo step. False: refused, nothing is exported. */
  async function save(): Promise<boolean> {
    const sheets = layout.value?.sheets.map((s) => s.name) ?? [];
    const ov = overrides();
    if (!sheets.length || !Object.keys(ov).length) return true;
    if (!placeHolds(place, at.value)) {
      o.notify("canvas_edit_conflict", undefined, true);
      // Told once: the pages are read from the file as it is now, and the next click goes on from there.
      at.value = { ...at.value, mark: place.fileMark() };
      stop();
      void refresh();
      return false;
    }
    const sheet = at.value.sheet ?? sheets[0];
    const send = () => o.editor.send((base) => o.edit.savePageSetup!(sheets, ov, base));
    const res = await send();
    if (!res) return false;
    let revision = res.revisionId;
    if (revision) {
      o.editor.record({
        sheet,
        cells: [],
        wide: true,
        replay: async (side) => {
          if (side === "before") {
            const id = revision;
            return !!(id && (await o.editor.send((base) => o.edit.revertOwnerEdit(id, base))));
          }
          const r = await send();
          if (r) revision = r.revisionId;
          return !!r;
        },
      });
    }
    return true;
  }

  async function exportPdf() {
    if (!offered() || exporting.value) return;
    // What the dialog shows now is exported, whatever happens while the setup is saved.
    const wanted = [job(), overrides(), o.locale()] as const;
    const file = o.file.key();
    exporting.value = true;
    error.value = null;
    try {
      if (saveToFile.value && canSave.value && !(await save())) return;
      if (o.file.key() !== file) return;
      const res: SheetPdfFile | null = await o.edit.exportPdf!(...wanted);
      if (!res) return;
      close();
      if (res.path) o.onExported(res.path, res.missingScripts ?? []);
    } catch (e) {
      error.value = errorText(e);
    } finally {
      exporting.value = false;
    }
  }

  /** The entry of a menu of the host's; none for a file that is not exported this way. */
  function menuItems(text: (key: SheetTextKey) => string): SheetMenuItem[] {
    return offered() ? [{ id: "export-pdf", label: text("sheet_pdf_export"), icon: "mdi:file-pdf-box", run: () => void show() }] : [];
  }

  return {
    open, mode, chosen, choices, touched, saveToFile, layout, page, pageList, pageSize, loading, exporting, error, fileArea, fileTitles,
    /** The sheet the dialog was opened on. */
    sheet: computed(() => at.value.sheet ?? ""),
    currentOnly, canSave, offered, menuItems, overrides, set, setMode, show, close, go, refresh, areaFromSelection, titlesFromSelection, exportPdf,
  };
}

export type SheetPdfExport = ReturnType<typeof useSheetPdfExport>;
