/**
 * The assembled spreadsheet editor: every part of this entry wired together over one host port
 * (`SheetShellPort`). `SheetEditor` draws it. Call it in `setup`, make the host's own tools with
 * what it returns, then call `attach(tools)` last, also without tools: the find bar, the reports
 * to the host, the formula row and the keys are made there, since they ask the tools.
 *
 * `find`, `ports`, `guard`, `coordinate`, `activeValue`, `dimmed`, `activeRef`, `activeBoxes`,
 * `rangeBoxes` and `copySelection` exist only after `attach`; a tool made before it
 * reads them through a function.
 */
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch, type Ref } from "vue";
import { canCut, goesOn, languageOf, NUMBERS_EN_US, rememberText, type CellRect, type FindAnswer, type FindMarks, type GridCell, type GridChart, type GridContext, type ListValidation, spillAt, wholeCalls } from "amba-office-render";
import type { CellReplacePort } from "../find";
import { officeView, readsOnly, viewerOf } from "../document/viewer";
import { SHEET_READS, type SheetMenuItem, type SheetShellPort, type SheetTextKey, type SheetTextParams } from "./sheetEditPorts";
import { useSheetEditGuard } from "./useSheetEditGuard";
import { useSheetEditor, type SheetEditorOptions } from "./useSheetEditor";
import { useSheetEditorView } from "./useSheetEditorView";
import { useSheetFillHandle } from "./useSheetFillHandle";
import { hostFindPages, useSheetFind } from "./useSheetFind";
import { useSheetFormulaHints } from "./useSheetFormulaHints";
import { useSheetFormulaPoint } from "./useSheetFormulaPoint";
import { useSheetFormulaState } from "./useSheetFormulaState";
import { cellsInUse } from "./cellsInUse";
import { useSheetGrid } from "./useSheetGrid";
import { useSheetHostPorts } from "./useSheetHostPorts";
import { useSheetKept } from "./useSheetKept";
import type { SheetSpill } from "./useSheetSpill";
import { useSheetCalculate } from "./useSheetCalculate";
import { useSheetKeys } from "./useSheetKeys";
import type { SheetNames } from "./useSheetNames";
import { useSheetNotice } from "./useSheetNotice";
import { useSheetOverlayBoxes } from "./useSheetOverlayBoxes";
import { useSheetPalette } from "./useSheetPalette";
import { useSheetPaste } from "./useSheetPaste";
import { useSheetPointer } from "./useSheetPointer";
import { useSheetSelection } from "./useSheetSelection";
import { sheetTabsPort, useSheetTabs } from "./useSheetTabs";
import type { SheetGridTable } from "./useSheetTableEdit";
import { useSheetZoom } from "./useSheetZoom";

export interface SheetShellOptions<S extends { name: string }> {
  host: SheetShellPort;
  /** The sheets as the host parsed them. */
  sheets: () => S[];
  /** A sheet without content: the stand-in for one the host has not parsed yet. */
  emptySheet: (name: string) => S;
  /** Formula view; a change sets it, the user may toggle it since. */
  showFormulas: () => boolean | undefined;
  /** Mark the cells whose value the crate computed because the file stored none. */
  computedMarks?: () => boolean;
  /** Mark the numbers that are stored as text; absent: off. */
  numberTextMarks?: () => boolean;
  /** A freeze for this view only; undefined shows the freeze the file has. */
  frozenView?: () => { rows: number; cols: number } | null | undefined;
  /** For tests: a canvas context (jsdom has none). */
  context?: (canvas: HTMLCanvasElement) => GridContext | null;
}

type Keys = { handleKey: (e: KeyboardEvent) => boolean };
type At = { x: number; y: number };

/** Tools the host plugs in. Every member may be missing. */
export interface SheetTools {
  /** Keys, asked in the order of `useSheetKeys`. Without `editOps` the paste keys still work. */
  keys?: { hideLines?: Keys; validation?: Keys & Partial<Pick<ListValidation, "follow">>; sortFilter?: Keys; drawings?: Keys; spill?: Keys & Partial<Pick<SheetSpill, "ranges">>; cellActions?: Keys; editOps?: Keys };
  /** The replace row; while it is open the find box searches through it. */
  replace?: CellReplacePort & { key: Readonly<Ref<string>>; search: (query: string) => Promise<FindAnswer> };
  /** The defined names: for the name box, and offered in a formula. */
  names?: Pick<SheetNames, "box" | "names">;
  validate?: SheetEditorOptions["validate"];
  replayResize?: SheetEditorOptions["replayResize"];
  /** The selected picture, shape or chart. */
  drawing?: () => GridChart | null;
  /** The anchor's formula while the active cell was spilled into. */
  spilledFormula?: () => string | null;
  pointer?: {
    /** Runs first on a left press: closes the tools' popovers. */
    beforeDown?: () => void;
    hasLink?: (row: number, col: number) => boolean;
    drawingLink?: (x: number, y: number, select: boolean) => boolean;
    pickDrawing?: (x: number, y: number) => boolean;
    dragDrawing?: { move: (e: PointerEvent, at: At) => void; drop: () => void };
  };
  /** The cell under the pointer, null off the cells. */
  hover?: (cell: GridCell | null) => void;
  click?: (e: MouseEvent, cell: GridCell | null) => void;
  /** Whether a cut may be marked now; absent: whenever the cells can be written. */
  canCut?: () => boolean;
  /** More entries of the cell menu, after the grid's own. */
  menuItems?: () => SheetMenuItem[];
  /** An object's own menu instead of the cell menu (see `useSheetHostPorts`). */
  objectMenu?: (at: At | null) => SheetMenuItem[] | null;
}

/** Notices that warn, and stay longer. */
const WARN_NOTICES = new Set<string>(["canvas_edit_conflict", "canvas_cells_moved", "canvas_cut_dropped", "canvas_edit_busy_notice", "canvas_edit_failed"]);
/** Those that say something went wrong: "a write is under way" does not cover them. */
const ERROR_NOTICES = new Set<string>(["canvas_edit_conflict", "canvas_edit_failed"]);
const NO_KEYS: Keys = { handleKey: () => false };

/** `host` as a viewer asks it: locked, and with its reads only. */
const viewerHost = (host: SheetShellPort): SheetShellPort =>
  Object.create(host, {
    edit: { value: readsOnly(host.edit, SHEET_READS), enumerable: true },
    locked: { value: () => true, enumerable: true },
    readOnlyFormat: { value: () => false, enumerable: true },
  }) as SheetShellPort;

export function useSheetShell<S extends { name: string }>(o: SheetShellOptions<S>) {
  const { viewing, navigator } = viewerOf(o.host);
  // Only shown: no write goes past this line, whatever the parts below and the host's tools do.
  const host = viewing ? viewerHost(o.host) : o.host;
  const { file } = host;
  // Whatever is typed or pasted here, half an emoji never makes the host refuse a write or a search.
  const edit = wholeCalls(host.edit);
  const search = wholeCalls(host.search);
  const text = (key: SheetTextKey, params?: SheetTextParams) => host.text(key, params);
  /** How cells are edited, for a [?]: the toolbar's when there is one, else the formula row's. */
  const editHelp = computed(() => (!editor.editable.value ? "" : editor.readOnly.value ? text("canvas_edit_busy_tip") : `${text("canvas_edit_tip")}\n${text("canvas_edit_tip_paste")}`));
  const helpInToolbar = ref(false);
  /** The host's tools, read when they are needed: they are made after the parts below. */
  let tools: SheetTools = {};

  const root = ref<HTMLElement | null>(null);
  const scroller = ref<HTMLElement | null>(null);
  const canvas = ref<HTMLCanvasElement | null>(null);

  // ─── Sheets ───
  function savedSheetIndex(): number {
    const i = host.activeSheet.load();
    return i !== null && i >= 0 && i < o.sheets().length ? i : 0;
  }
  /** Indexes every sheet of the file, hidden ones included. */
  const activeSheetIndex = ref(savedSheetIndex());
  const tabs = useSheetTabs<S>({
    editor: () => editor,
    editable: () => !host.locked() && file.has() && file.sheetsEditable(),
    edit,
    file,
    parsed: o.sheets,
    emptySheet: o.emptySheet,
    fileVersion: () => {
      const v = host.fileVersion();
      return v === undefined ? undefined : String(v);
    },
    activeSheetIndex,
    notify: (k, p) => {
      if (refusedNotice(k, p)) return;
      showNotice(text(k, p), k.endsWith("_last") ? "warn" : "ok", 3000);
    },
  });
  const tabBar = sheetTabsPort(tabs, text);
  const currentSheet = computed<S | undefined>(() => tabs.sheetOf(tabs.activeName.value));
  const sheetName = () => currentSheet.value?.name;
  const sheetNames = () => tabs.names.value;

  // ─── Notices ───
  const showFormulas = ref(!!o.showFormulas());
  const { notice, noticeTone, noticeSheet, showNotice, noteSheet } = useSheetNotice({ busy: () => text("canvas_edit_busy_notice"), locale: () => host.locale() });
  // An edit the binary save refused: the notice (the refusal's own text when the host has one,
  // `p.code` is its message) offers the .xlsx copy.
  const refused = ref<string | null>(null);
  /** The notice shown is such a refusal. */
  const refusedShown = computed(() => !!refused.value && notice.value === refused.value);
  function refusedNotice(key: SheetTextKey, p?: SheetTextParams): boolean {
    // It leaves the refusal shown, with its offer.
    if (key === "canvas_edit_busy_notice") return false;
    refused.value = key === "canvas_xls_refused" ? (host.refusalText(String(p?.code ?? "")) ?? text("canvas_xls_refused")) : null;
    if (refused.value) showNotice(refused.value, "warn", 8000);
    return !!refused.value;
  }
  /** Asks the host for an .xlsx copy of the legacy file, opened at the cell the user is on. */
  function saveCopy() {
    host.saveCopy({ sheet: activeSheetIndex.value, row: sel.active.value.row, col: sel.active.value.col });
  }

  // ─── Grid ───
  const zoom = useSheetZoom({
    store: host.zoom,
    scroller,
    shown: () => grid.zoom.value,
    fileZoom: () => grid.layout.value?.zoom,
    anchor: { geometry: () => geometry.value, view: () => view.value, scrollTo: (l, t) => grid.scrollTo(l, t) },
  });
  const selectionRect = ref<CellRect | null>(null);
  const findMarks = shallowRef<FindMarks | null>(null);
  // Texts committed before the grid closed are still written (a check may hold them): on the version
  // shown last, which the grid forgets, so this comes before the grid's own clean-up.
  // An Excel table beside such a text still grows, so its tables are kept too.
  let closed: { version: string | undefined; tables: readonly SheetGridTable[] | null | undefined } | null = null;
  onBeforeUnmount(() => (closed = { version: grid.layout.value?.fileVersion, tables: grid.layout.value?.tables }));
  const grid = useSheetGrid({
    host: host.grid,
    sheetName,
    locale: () => host.locale(),
    showFormulas: () => showFormulas.value,
    computedMarks: o.computedMarks,
    numberTextMarks: o.numberTextMarks,
    editing: () => editor.editing.value,
    fileVersion: () => host.fileVersion(),
    selection: () => selectionRect.value,
    find: () => findMarks.value,
    scroller,
    canvas,
    palette: useSheetPalette(root, () => host.dark(), () => grid.schedule()),
    context: o.context,
    zoomChoice: () => zoom.choice.value,
    frozenView: o.frozenView,
    drawing: () => tools.drawing?.() ?? null,
    viewing,
    inUse: () => cellsInUse(sheetName(), sel.usedRanges.value, editor.owed(), editor.editing.value),
    onRead: (old, next, version) => editor.sheetRead(old, next, version),
  });
  const { geometry, view } = grid;

  function reveal(row: number, col: number) {
    const geo = geometry.value;
    if (!geo) return;
    const to = geo.reveal(row, col, view.value);
    if (to.scrollLeft !== view.value.scrollLeft || to.scrollTop !== view.value.scrollTop) grid.scrollTo(to.scrollLeft, to.scrollTop);
  }
  /**
   * The grid's focus is the editor's field, which an input method can type into. With an open
   * editor the scroller takes it first: that leaves the editor, which writes its text.
   */
  function focusGrid() {
    if (editorView.input.value && !editor.editing.value) editorView.focusField();
    else scroller.value?.focus({ preventScroll: true });
  }

  // ─── Selection and pointer ───
  /** The filled cells around a cell of the shown sheet. */
  const region = async (row: number, col: number) => {
    const sheet = sheetName();
    return sheet ? host.region(sheet, row, col) : null;
  };
  const sel = useSheetSelection({
    geometry,
    cellLoaded: grid.cellLoaded,
    pageRows: () => geometry.value?.pageRows(view.value) ?? 1,
    reveal,
    // Select all in a table steps data → table → sheet; Tab on its last cell adds a row.
    tables: () => grid.layout.value?.tables,
    addTableRow: (table, row, col) => editor.tables.addRow(table, row, col),
    // Select all reads loaded tiles at once; an unloaded one is loaded (undefined).
    filledNow: (row, col) => {
      if (!grid.isLoaded(row, col)) return undefined;
      const at = grid.cellAt(row, col);
      return !!at && at.cell.value.kind !== "empty";
    },
    region,
  });
  watch(
    () => sel.range.value,
    (r) => {
      selectionRect.value = r;
    },
    { immediate: true },
  );
  const pointer = useSheetPointer({
    mac: host.mac,
    scroller,
    geometry,
    view,
    zoom: grid.zoom,
    sel,
    scrollTo: grid.scrollTo,
    hold: (on) => ports.hold(on),
    openEditor: () => editor.open(),
    hasLink: (r, c) => !!tools.pointer?.hasLink?.(r, c),
    drawingLink: (x, y, add) => !!tools.pointer?.drawingLink?.(x, y, add),
    pickDrawing: (x, y) => !!tools.pointer?.pickDrawing?.(x, y),
    get dragDrawing() {
      return tools.pointer?.dragDrawing;
    },
    beforeDown: () => {
      // Pressed while the last text is still being checked: that text no longer holds the editor open.
      editor.leaveCheck();
      tools.pointer?.beforeDown?.();
      editorView.release();
    },
  });
  const { pointAt } = pointer;

  watch(grid.error, (e) => e && host.openFailed(e));

  /** Resolves once the active sheet's layout has loaded (or failed). */
  async function ready() {
    await nextTick();
    if (!grid.loading.value) return;
    await new Promise<void>((resolve) => {
      const stop = watch(grid.loading, (l) => {
        if (!l) {
          stop();
          resolve();
        }
      });
    });
  }

  // ─── Editing ───
  const editor = useSheetEditor({
    edit,
    file,
    locked: () => host.locked(),
    fileBusy: () => host.busy(),
    sheetName,
    fileVersion: () => (closed ? closed.version : grid.layout.value?.fileVersion),
    active: () => sel.active.value,
    cellAt: (r, c) => grid.cellAt(r, c),
    locale: () => host.locale(),
    move: (dr, dc) => sel.move(dr, dc),
    selectCells: (cells) => {
      if (cells.length === 1) return sel.select(cells[0].row, cells[0].col);
      const rows = cells.map((c) => c.row);
      const cols = cells.map((c) => c.col);
      sel.selectRect({ firstRow: Math.min(...rows), lastRow: Math.max(...rows), firstCol: Math.min(...cols), lastCol: Math.max(...cols) });
    },
    preview: (cells) => (closed ? { settle() {}, drop() {} } : grid.preview(cells)),
    reload: () => (closed ? undefined : grid.reload()),
    closed: () => !!closed,
    // A grid that goes away takes the focus from nobody.
    focusGrid: () => (closed || editor.leaving() ? undefined : focusGrid()),
    multiline: () => editorView.multiline(),
    notify: (key, params) => {
      if (refusedNotice(key, params)) return;
      if (key === "canvas_edit_busy_notice" && host.locked()) guard.block();
      else if (WARN_NOTICES.has(key)) showNotice(text(key, params), "warn", 4000, ERROR_NOTICES.has(key));
      else showNotice(text(key, params));
    },
    onEdited: (e) => host.cellEdited(e),
    onWritten: (sheet) => sheet !== sheetName() && noteSheet(text("canvas_on_sheet", { name: sheet })),
    replayResize: (sheet, step, side) => tools.replayResize?.(sheet, step, side) ?? Promise.resolve(false),
    editorKey: (e) => hints.onKey(e) || point.onKey(e),
    tables: () => (closed ? closed.tables : grid.layout.value?.tables),
    mayReplace: () => kept.mayReplace(),
    grounded: grid.grounded,
    cellRead: (row, col) => grid.grounded(row, col) && grid.isLoaded(row, col),
    spillAnchor: (row, col) => {
      const at = spillAt(tools.keys?.spill?.ranges?.value ?? [], row, col);
      return at && (at.firstRow !== row || at.firstCol !== col) ? { row: at.firstRow, col: at.firstCol } : null;
    },
    validate: (sheet, row, col, value) => tools.validate?.(sheet, row, col, value) ?? true,
  });
  const calculation = useSheetCalculate({ edit, editor, sheetName, fileVersion: () => grid.layout.value?.fileVersion, valuesWait: () => !!grid.layout.value?.valuesWait });
  // The text of the cell being typed in is not painted.
  watch(editor.editing, () => grid.schedule());
  const editorView = useSheetEditorView({ editor, geometry, view, cellAt: grid.cellAt, scroller, active: () => sel.active.value, refused: () => void guard.block(), reveal: (r, c) => reveal(r, c), testContext: o.context });
  const point = useSheetFormulaPoint({
    editor,
    mac: host.mac,
    geometry,
    view,
    scroller,
    input: editorView.input,
    sheetName,
    sheetNames,
    activeSheetIndex,
    select: (r, c) => sel.select(r, c),
    reveal,
    pointAt,
  });
  const hints = useSheetFormulaHints({ editor, input: editorView.input, locale: () => host.locale(), sheet: sheetName, file: file.key, tables: () => grid.layout.value?.tables, names: () => tools.names?.names.value.map((n) => n.name) });
  const canWrite = () => editor.editable.value && !editor.readOnly.value;
  const fill = useSheetFillHandle({
    edit,
    file,
    geometry,
    view,
    selection: () => sel.range.value,
    sheetName,
    canFill: () => !!edit.fill && canWrite() && !editor.editing.value && !editor.saving.value,
    pointAt,
    cellLoaded: grid.cellLoaded,
    selectRect: sel.selectRect,
    editor,
    scrollTo: grid.scrollTo,
    modeLabel: (m) => text(m === "series" ? "canvas_fill_mode_series" : "canvas_fill_mode_copy"),
    tables: () => grid.layout.value?.tables,
    notify: (k) => showNotice(text(k), "warn", 4000),
  });
  const paste = useSheetPaste({
    editor,
    edit,
    ownCopy: host.ownCopy,
    copying: () => ports.copying(),
    file,
    sheetName,
    locale: () => host.locale(),
    selection: () => sel.usedRange.value,
    selectRect: (r) => sel.selectRect(r),
    notify: (k, p, warn) => (warn || WARN_NOTICES.has(k) ? showNotice(text(k, p), "warn", 4000, ERROR_NOTICES.has(k)) : showNotice(text(k, p))),
  });

  /** The grid cell under a pointer event, or null (headers, scrollbars). */
  function cellUnder(e: MouseEvent): GridCell | null {
    const geo = geometry.value;
    if (!geo) return null;
    const { x, y } = pointAt(e);
    const hit = geo.hit(x, y, view.value);
    return hit.area === "cell" ? { row: hit.row, col: hit.col } : null;
  }
  /**
   * An event of the waiting field (no cell edited) is the grid's own: true, and its target reads as
   * the grid from here on. Otherwise a host that leaves shortcuts to text fields would drop those
   * pressed on a selected cell.
   */
  function ofWaitingField(e: Event): boolean {
    if (editor.editing.value || !editorView.input.value || e.target !== editorView.input.value) return false;
    Object.defineProperty(e, "target", { value: scroller.value, configurable: true });
    return true;
  }
  function onPaste(e: ClipboardEvent) {
    // The field takes no pasted text: cells are pasted, or nothing.
    if (ofWaitingField(e)) e.preventDefault();
    if (!guard.onPaste(e)) paste.onPaste(e);
  }
  /** The Name box took a typed address. */
  function goTo(row: number, col: number) {
    sel.select(row, col);
    focusGrid();
  }

  // ─── What asks the host's tools: made by `attach` ───
  /** A legacy file shows the banner (it saves an .xlsx copy); a read-only one prompts on a blocked edit. */
  const legacy = computed(() => file.binaryExt() !== null || host.readOnlyFormat());

  function makeFind() {
    const { replace } = tools;
    const searchPage = hostFindPages({ file, search, sheetName, locale: () => host.locale() }, () => (replace?.open.value ? replace.search : null));
    return useSheetFind({
      searchPage,
      cancel: searchPage.cancel,
      scope: () => `${sheetName() ?? ""}\u0000${grid.layout.value?.fileVersion ?? ""}\u0000${replace?.key.value ?? ""}`,
      active: () => sel.active.value,
      go: (c) => sel.select(c.row, c.col),
      focusGrid,
      onReplace: () => replace?.show(),
      onClose: () => replace?.close(),
    });
  }
  function makePorts() {
    return useSheetHostPorts({
      geometry,
      view,
      sheetName,
      sheetless: file.sheetless,
      locale: () => host.locale(),
      fileKey: () => file.key(),
      sel,
      scroller,
      editing: () => !!editor.editing.value,
      cell: { loaded: grid.isLoaded, at: grid.cellAt, load: grid.cellLoaded },
      scrollTo: grid.scrollTo,
      zoom: () => grid.zoom.value,
      labels: () => ({ copy: text("canvas_menu_copy"), copyValues: text("canvas_menu_copy_values"), find: text("canvas_menu_find"), edit: text("canvas_menu_edit_cell"), cut: text("canvas_menu_cut") }),
      groupMenu: host.groupMenu && ((items) => host.groupMenu!(items)),
      placeKey: (p) => host.placeKey(p),
      cut: { can: () => (tools.canCut ? tools.canCut() : canCut({ editable: editor.editable.value, readOnly: editor.readOnly.value, editing: !!editor.editing.value })), begin: paste.beginCut, end: paste.cancelCut },
      actions: {
        copied: (count) => showNotice(text("canvas_copied", { count })),
        refused: (key, params) => showNotice(text(key, params), "warn", 4000, key === "office_kept_copy_failed" || key === "canvas_copy_here_only"),
        find: viewing ? undefined : (t) => find.open(t),
        edit: () => editor.open(),
        canEdit: canWrite,
        hideEdit: () => file.sheetless() || legacy.value || host.locked(),
      },
      emitPlace: (p) => host.placeChanged(p),
      emitMenu: (r) => host.openMenu(r),
      copiedBlock: (c) => paste.copied(c),
      extraItems: () => tools.menuItems?.() ?? [],
      objectMenu: (at) => tools.objectMenu?.(at) ?? null,
    });
  }
  const makeFormula = () => useSheetFormulaState({ grid, sel, editor, spilledFormula: () => tools.spilledFormula?.() ?? null });
  const makeBoxes = () => useSheetOverlayBoxes({ geometry, view, active: sel.active, ranges: sel.ranges, isRange: sel.isRange, highlight: () => null, activeSheetIndex });
  const makeGuard = () =>
    useSheetEditGuard({
      legacy: () => host.readOnlyFormat(),
      locked: () => host.locked(),
      prompt: () => showNotice(text("canvas_legacy_save_as"), "warn", 4000),
      lockedPrompt: () => viewing || showNotice(text("office_locked_tip")),
    });
  function makeKeys() {
    // The keys of the host's tools change the file: a viewer has none of them.
    const k: SheetTools["keys"] = viewing ? { editOps: NO_KEYS } : (tools.keys ?? {});
    return useSheetKeys({
      legacy: guard,
      sheetTabs: tabs,
      validation: k.validation ?? NO_KEYS,
      ports,
      sortFilter: k.sortFilter ?? NO_KEYS,
      calculate: calculation,
      hideLines: k.hideLines,
      zoom,
      editOps: k.editOps ?? paste,
      spill: k.spill,
      cellActions: k.cellActions ?? NO_KEYS,
      find: viewing ? undefined : find,
      replace: { show: () => void tools.replace?.show() },
      editor,
      sel,
      showFormulas,
      drawings: k.drawings,
      tabLeaves: viewing,
    });
  }
  let find!: ReturnType<typeof makeFind>;
  let ports!: ReturnType<typeof makePorts>;
  let formula!: ReturnType<typeof makeFormula>;
  let boxes!: ReturnType<typeof makeBoxes>;
  let guard!: ReturnType<typeof makeGuard>;
  let keys!: ReturnType<typeof makeKeys>;

  /** Plugs the host's tools in and makes the rest. Once, in `setup`, after the tools are made. */
  function attach(t: SheetTools = {}) {
    tools = t;
    // Its alert is for a text the open cell waits with, not for one the user has left.
    // Once the grid is closed no cell can take a refused text back, so the alert asks after all,
    // unless the host takes it (`editor.leave`).
    t.keys?.validation?.follow?.((...cell) => {
      const whose = editor.checkOf(...cell);
      return closed && whose === "left" && !editor.leaving() ? "open" : whose;
    });
    find = makeFind();
    watch(find.marks, (m) => (findMarks.value = m), { immediate: true });
    ports = makePorts();
    formula = makeFormula();
    boxes = makeBoxes();
    guard = makeGuard();
    keys = makeKeys();

    // Another sheet: the open cell is committed before the selection moves.
    watch(activeSheetIndex, (i) => {
      const keeps = point.keepsEditing();
      if (!editor.leaveCheck() && !keeps && !editor.setAside()) void editor.commit(null);
      sel.select(0, 0, false, false);
      find.index.value = -1;
      grid.scrollTo(0, 0);
      host.activeSheet.save(i);
    });
    watch(o.showFormulas, (v) => {
      if (v !== undefined) showFormulas.value = v;
    });
    // Another file.
    watch(
      () => file.key(),
      () => {
        // Its text is not written into this file: it is shown a last time.
        editor.leaveCheck();
        editor.editing.value = null;
        editor.clearHistory();
        activeSheetIndex.value = savedSheetIndex();
        ports.forget();
      },
    );
  }

  /** The typed text the file did not take (`SheetKeptBar`). */
  const kept = useSheetKept({ locale: () => host.locale(), editor, grid, sheetName, sheetNames, activeSheetIndex, focusGrid });

  /**
   * A text copied out of a field of the sheet: a number in it has the person's signs, which a paste must
   * not guess. One out of a formula has a point for its decimals, as the file has it.
   */
  function copiedText(e: Event) {
    const el = e.target;
    const field = el instanceof HTMLTextAreaElement || el instanceof HTMLInputElement;
    const copied = field ? el.value.slice(el.selectionStart ?? 0, el.selectionEnd ?? 0) : (document.getSelection()?.toString() ?? "");
    if (!copied) return;
    const locale = host.locale();
    const formula = field && el.value.startsWith("=");
    rememberText(copied, formula ? { language: languageOf(locale), numbers: NUMBERS_EN_US } : locale);
  }

  // ─── What a host with bars of its own works with ───
  const shownSheets = computed(() => tabs.visible.value.map((s) => s.name));
  const handle = officeView({
    kind: "sheet",
    zoom: {
      get percent() { return zoom.pct.value; },
      fitted: false,
      set: (percent) => zoom.set(percent),
      step: (direction) => zoom.step(direction),
      fit: null,
    },
    parts: {
      get count() { return shownSheets.value.length; },
      get current() { return shownSheets.value.indexOf(tabs.activeName.value ?? ""); },
      get names() { return shownSheets.value; },
      go(index) {
        const name = shownSheets.value[Math.min(shownSheets.value.length - 1, Math.max(0, index))];
        if (name !== undefined) tabs.select(name);
      },
    },
    find: {
      get query() { return find.query.value; },
      get count() { return find.matches.value.length; },
      get more() { return find.truncated.value; },
      get current() { return find.matches.value.length ? find.index.value : -1; },
      options: null,
      async search(query) {
        find.query.value = query;
        await find.refresh();
        const [first] = find.matches.value;
        if (!first || find.query.value !== query || find.index.value >= 0) return;
        find.index.value = 0;
        sel.select(first.row, first.col);
      },
      next: () => void find.next(),
      previous: () => void find.prev(),
      clear: () => find.clear(),
    },
  });

  return {
    region,
    host,
    /** The file is only shown (`viewer` of the port); its sheet tabs show with `navigator`. */
    viewing,
    navigator,
    /** Zoom, sheets and find for a host with bars of its own. After `attach`. */
    view: handle,
    text,
    editHelp,
    helpInToolbar,
    calculation,
    kept,
    root,
    scroller,
    canvas,
    grid,
    sel,
    pointer,
    editor,
    editorView,
    point,
    hints,
    fill,
    paste,
    zoom,
    tabs,
    tabBar,
    activeSheetIndex,
    currentSheet,
    showFormulas,
    legacy,
    notice,
    noticeTone,
    noticeSheet,
    showNotice,
    /** The notice shown is a refused save of a binary file: a host offers the copy beside it. */
    refusedShown,
    saveCopy,
    pointAt,
    cellUnder,
    reveal,
    ready,
    goTo,
    focusGrid,
    copiedText,
    /** Paints now, without waiting for the frame. */
    flush: grid.flush,
    onHover: (cell: GridCell | null) => tools.hover?.(cell),
    onClick: (e: MouseEvent, cell: GridCell | null) => void (pointer.linkTookClick() || tools.click?.(e, cell)),
    attach,
    get nameBox() {
      return tools.names?.box;
    },
    get replace() {
      return tools.replace;
    },
    get find() {
      return find;
    },
    get ports() {
      return ports;
    },
    get guard() {
      return guard;
    },
    get activeRef() {
      return formula.activeRef;
    },
    get coordinate() {
      return formula.coordinate;
    },
    get activeValue() {
      return formula.activeValue;
    },
    get dimmed() {
      return formula.dimmed;
    },
    get activeBoxes() {
      return boxes.activeBoxes;
    },
    get rangeBoxes() {
      return boxes.rangeBoxes;
    },
    /**
     * A key of the formula bar. While the text committed there is still being checked it may be the
     * next cell's: then it goes the way of the grid's keys.
     */
    onBarKey(e: KeyboardEvent) {
      if (editor.checking.value && goesOn(e) && editor.leaveCheck()) keys.onKeyDown(e, true);
      else editor.handleEditorKey(e);
    },
    onKeyDown: (e: KeyboardEvent) => keys.onKeyDown(e, ofWaitingField(e)),
    onPaste,
    get copySelection() {
      return keys.copySelection;
    },
  };
}

export type SheetShell<S extends { name: string } = { name: string }> = ReturnType<typeof useSheetShell<S>>;
