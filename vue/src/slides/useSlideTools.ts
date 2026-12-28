/** The slide toolbar: which command is in which tab, in what order, and what goes first when the window is narrow. */
import { computed, type Ref } from "vue";
import { modKey, type FormatControl } from "../format-bar";
import { useOfficeI18n } from "../i18n";
import { systemKeys } from "../lib/systemKeys";
import { grouped, type ToolCommand, type ToolTab } from "../tool-tabs";
import type { SlideTextKey } from "./slideMessages";
import type { SlideChartKind } from "./types";
import { zMoveBlocked, type ZMove } from "./slideArrange";
import { shapesOf } from "./slideSelection";
import { stepGap } from "./slideStrip";
import { MOVES } from "./useSlideArrange";
import type { useSlideArrange } from "./useSlideArrange";
import type { useSlideFormat } from "./useSlideFormat";
import { TABLE_COLS, TABLE_ROWS, type useSlideInsert } from "./useSlideInsert";
import type { useSlideNotes } from "./useSlideNotes";
import { canDuplicate, type useSlideObjects } from "./useSlideObjects";
import type { useSlidePlaceholders } from "./useSlidePlaceholders";
import type { useSlideStrip } from "./useSlideStrip";
import { ACTIONS } from "./useSlideTable";
import type { useSlideTableCell } from "./useSlideTableCell";
import type { useSlideTransform } from "./useSlideTransform";
import type { useSlideTyping } from "./useSlideTyping";
import type { PptxSlideLayout } from "./types";

export interface SlideToolsOptions {
  strip: ReturnType<typeof useSlideStrip>;
  typing: ReturnType<typeof useSlideTyping>;
  format: ReturnType<typeof useSlideFormat>;
  objects: ReturnType<typeof useSlideObjects>;
  arrange: ReturnType<typeof useSlideArrange>;
  insert: ReturnType<typeof useSlideInsert>;
  placeholders: ReturnType<typeof useSlidePlaceholders>;
  cell: ReturnType<typeof useSlideTableCell>;
  transform: ReturnType<typeof useSlideTransform>;
  notes: ReturnType<typeof useSlideNotes>;
  layout: () => PptxSlideLayout | null;
  current: () => number;
  go: (slide: number) => void;
  /** The host has pictures to pick from; it writes a PDF; it shows the zoom elsewhere. */
  pictures: boolean;
  pdf: () => boolean;
  zoomElsewhere: () => boolean;
  thumbsOpen: Ref<boolean>;
  notesOpen: Ref<boolean>;
  copied: () => boolean;
  copyText: () => void;
  openFind: () => void;
  t: (key: SlideTextKey, params?: Record<string, string | number>) => string;
}

const CHARTS: { kind: SlideChartKind; icon: string }[] = [
  { kind: "column", icon: "mdi:chart-bar" },
  { kind: "bar", icon: "mdi:chart-gantt" },
  { kind: "line", icon: "mdi:chart-line" },
  { kind: "pie", icon: "mdi:chart-pie" },
];

/** Home, group by group; the number says how long a command stays in a narrow bar. */
const HOME: Array<Array<[id: string, fold: number | false]>> = [
  [["font", 100], ["sizeDown", 50], ["size", 90], ["sizeUp", 50]],
  [["bold", false], ["italic", false], ["underline", false], ["strike", 10], ["fontColor", 80]],
  [["align:left", 70], ["align:center", 70], ["align:right", 70], ["align:justify", 70], ["bullets", 65], ["indentLess", 30], ["indentMore", 30]],
];

export function useSlideTools(o: SlideToolsOptions) {
  const { t: office } = useOfficeI18n();
  const { edits } = o.strip;
  const mod = modKey();
  const mac = mod === "⌘";
  /** The slides cannot be written now: another writer has the file, or a write is on its way. */
  const off = () => !edits.canEdit.value;
  const count = () => o.layout()?.slideCount ?? 0;

  /** Grey only when it is certain that there is nothing to undo or redo. */
  const canUndo = computed(() => {
    const x = o.typing.session.value;
    const typed = !!x && (!!x.held || x.text !== x.saved || o.typing.composing.value);
    return edits.undoStack.value.length > 0 || edits.saving.value || typed || o.typing.writing.value || o.notes.unsaved.value || o.transform.pending.value;
  });
  // Not while something else is written, which never makes anything to redo: it would go on and off with every key.
  const canRedo = computed(() => edits.redoStack.value.length > 0 || edits.stepping());

  /** The text format commands; without text being typed they are there and grey, and say nothing of a text. */
  const texts = computed(() => {
    const on = o.format.visible.value;
    const grey = (c: FormatControl): FormatControl => (on || c.kind === "separator" ? c : c.kind === "select" ? { ...c, value: "", disabled: true } : { ...c, disabled: true });
    return new Map(o.format.controls.value.map((c) => [c.id, grey(c)]));
  });
  const home = (): ToolCommand[][] => [
    [
      { kind: "button", id: "undo", icon: "mdi:undo", label: office("tool_undo"), shortcut: mac ? "⌘Z" : "Ctrl+Z", disabled: !canUndo.value, fold: false },
      { kind: "button", id: "redo", icon: "mdi:redo", label: office("tool_redo"), shortcut: mac ? "⌘⇧Z" : "Ctrl+Y", disabled: !canRedo.value, fold: false },
    ],
    ...HOME.map((group) =>
      group.flatMap(([id, fold]): ToolCommand[] => {
        const c = texts.value.get(id);
        return c && c.kind !== "separator" ? [{ ...c, fold }] : [];
      }),
    ),
  ];

  const insert = (): ToolCommand[][] => {
    // A .ppt cannot take them (the tab's [?] says so).
    const no = off() || edits.isPpt.value;
    return [
      [
        ...(o.pictures ? [{ kind: "button" as const, id: "picture", testid: "slides-insert-picture", icon: "mdi:image-plus-outline", label: o.t("slides_insert_picture"), disabled: no, fold: 90 }] : []),
        {
          kind: "grid",
          id: "insertTable",
          testid: "slides-insert-table",
          icon: "mdi:table-plus",
          label: o.t("slides_insert_table"),
          rowsLabel: o.t("slides_insert_table_rows"),
          colsLabel: o.t("slides_insert_table_cols"),
          insertLabel: o.t("slides_insert"),
          maxRows: TABLE_ROWS,
          maxCols: TABLE_COLS,
          disabled: no,
          fold: 80,
        },
        {
          kind: "menu",
          id: "insertChart",
          testid: "slides-insert-chart",
          icon: "mdi:chart-box-plus-outline",
          label: o.t("slides_insert_chart"),
          options: CHARTS.map((c) => ({ value: c.kind, icon: c.icon, label: o.t(`slides_chart_${c.kind}` as const), testid: `slides-insert-chart-${c.kind}` })),
          disabled: no,
          fold: 70,
        },
      ],
      [{ kind: "button", id: "textBox", testid: "slides-add-textbox", icon: "mdi:textbox", label: o.t("slides_add_textbox"), disabled: no, fold: 60 }],
    ];
  };

  /** The slides selected in the strip, and the layouts of the one shown, as in the menu of a thumbnail. */
  const picked = () => o.strip.selected.value;
  const layouts = () => o.objects.layoutItem(o.current(), picked().length < 2)[0];
  const slide = (): ToolCommand[][] => {
    const [no, n, item] = [off(), picked().length, layouts()];
    return [
      [
        { kind: "button", id: "slideAdd", icon: "mdi:plus", label: o.t("slides_add"), disabled: no, fold: 90 },
        { kind: "button", id: "slideDuplicate", icon: "mdi:content-duplicate", label: n > 1 ? o.t("slides_menu_duplicate_n", { n }) : o.t("slides_menu_duplicate"), shortcut: `${mod}D`, disabled: no || edits.isPpt.value, fold: 70 },
        { kind: "button", id: "slideDelete", icon: "mdi:delete-outline", label: n > 1 ? o.t("slides_menu_delete_n", { n }) : o.t("slides_menu_delete"), disabled: no || n >= count(), fold: 60 },
      ],
      [
        { kind: "button", id: "slideUp", icon: "mdi:arrow-up", label: o.t("slides_menu_move_up"), shortcut: systemKeys("⌥↑"), disabled: no || stepGap(picked(), -1, count()) === null, fold: 50 },
        { kind: "button", id: "slideDown", icon: "mdi:arrow-down", label: o.t("slides_menu_move_down"), shortcut: systemKeys("⌥↓"), disabled: no || stepGap(picked(), 1, count()) === null, fold: 50 },
      ],
      item?.children?.length
        ? [{ kind: "menu", id: "slideLayout", icon: "mdi:view-dashboard-outline", label: item.label, options: item.children.map((c) => ({ value: c.id, label: c.label, active: c.checked, disabled: c.disabled })), disabled: item.disabled, fold: 80 }]
        : [],
    ];
  };

  const view = (): ToolCommand[][] => [
    [
      { kind: "toggle", id: "thumbs", testid: "slides-thumbs-toggle", icon: "mdi:page-layout-sidebar-left", label: o.t("slides_thumbnails"), active: o.thumbsOpen.value, fold: 80 },
      { kind: "toggle", id: "notes", testid: "slides-notes-toggle", icon: "mdi:note-text-outline", label: o.t("slides_notes"), active: o.notesOpen.value, fold: 70 },
    ],
    o.zoomElsewhere() ? [] : [{ kind: "custom", id: "zoom", label: office("tool_zoom"), fold: 90 }],
    [{ kind: "button", id: "copyText", testid: "slides-copy", icon: o.copied() ? "mdi:check" : "mdi:content-copy", label: o.copied() ? o.t("slides_copied") : o.t("slides_copy_text"), fold: 60 }],
    // It has a menu of its own, which needs room: it stays in the bar.
    o.pdf() ? [{ kind: "custom", id: "pdf", label: o.t("slides_export_pdf"), fold: false }] : [],
  ];

  const shape = (): ToolCommand[][] => {
    const [s, no, l] = [o.cell.shape.value!, off(), o.layout()];
    const all = l ? shapesOf(l, o.current()) : [];
    return [
      MOVES.map((m) => ({ kind: "button" as const, id: `arrange:${m.to}`, icon: m.icon, label: o.t(m.label), disabled: no || zMoveBlocked(all, s.id, m.to), fold: 60 })),
      [
        ...(canDuplicate(s) ? [{ kind: "button" as const, id: "shapeDuplicate", icon: "mdi:content-duplicate", label: o.t("slides_menu_duplicate_shape"), shortcut: `${mod}D`, disabled: no || edits.isPpt.value, fold: 80 }] : []),
        { kind: "button", id: "shapeDelete", icon: "mdi:delete-outline", label: o.t("slides_menu_delete_shape"), disabled: no, fold: 70 },
      ],
      [
        ...(s.kind === "picture" && o.pictures ? [{ kind: "button" as const, id: "replacePicture", icon: "mdi:image-edit-outline", label: o.t("slides_menu_replace_image"), disabled: no, fold: 90 }] : []),
        ...(s.element === "chart" ? [{ kind: "button" as const, id: "chartData", icon: "mdi:table-edit", label: o.t("slides_menu_chart_data"), disabled: no, fold: 90 }] : []),
      ],
    ];
  };
  const table = (): ToolCommand[][] => {
    const no = off() || edits.isPpt.value;
    const some = (ids: string[], fold: number) => ACTIONS.filter((a) => ids.includes(a.id)).map((a) => ({ kind: "button" as const, id: `table:${a.id}`, icon: a.icon, label: o.t(a.key), disabled: no, fold }));
    return [some(["row_above", "row_below", "col_left", "col_right"], 60), some(["delete_row", "delete_col"], 50)];
  };

  const tabs = computed<ToolTab[]>(() => {
    const can = edits.editable.value;
    const inserts = edits.isPpt.value ? o.t("slides_ppt_insert_off") : `${o.t("slides_insert_table_tip")}\n${o.t("slides_insert_chart_tip")}`;
    const edit: ToolTab[] = [
      { id: "home", label: office("tool_tab_home"), controls: grouped("home", home()), help: o.t("slides_fmt_help") },
      { id: "insert", label: office("tool_tab_insert"), controls: grouped("insert", insert()), help: inserts },
      { id: "slide", label: office("tool_tab_slide"), controls: grouped("slide", slide()), help: o.t("slides_strip_tip") },
    ];
    return [
      ...(can ? edit : []),
      { id: "view", label: office("tool_tab_view"), controls: grouped("view", view()) },
      ...(can && o.cell.shape.value ? [{ id: "shape", label: office("tool_tab_shape"), context: true, controls: grouped("shape", shape()) }] : []),
      // As the menu of a table: with a cell only. A table reached by keys, or a new one, has none yet.
      ...(can && o.cell.known.value ? [{ id: "table", label: office("tool_tab_table"), context: true, controls: grouped("table", table()), help: o.t("slides_table_help") }] : []),
    ];
  });
  const end = computed<ToolCommand[]>(() => [
    { kind: "button", id: "prev", testid: "slides-prev", icon: "mdi:chevron-left", label: o.t("slides_prev"), disabled: o.current() <= 0 },
    { kind: "custom", id: "position", label: o.t("slides_slide_of", { slide: o.current() + 1, total: count() }) },
    { kind: "button", id: "next", testid: "slides-next", icon: "mdi:chevron-right", label: o.t("slides_next"), disabled: o.current() >= count() - 1 },
    { kind: "button", id: "find", testid: "slides-find-open", icon: "mdi:magnify", label: o.t("canvas_menu_find"), shortcut: `${mod}F` },
  ]);

  /** What ⌘Z and ⌘⇧Z do: with the text being typed, with a move that is not written yet, else with the file. */
  function history(redo: boolean) {
    if (o.typing.composing.value) return;
    if (o.typing.active.value) void o.typing.undoRedo(redo);
    else if (redo) void edits.redo();
    else if (!o.transform.takeBack()) void edits.undo();
  }

  /** `act` on the slides or shapes: typing ends first, as with a press elsewhere, and its text is written. */
  function afterTyping(act: () => unknown) {
    if (o.typing.active.value) void o.typing.end().then(act);
    else act();
  }
  const acts: Record<string, (value?: string) => unknown> = {
    picture: () => (o.insert.picking.value = true),
    insertTable: (v) => {
      const [rows, cols] = (v ?? "").split("x").map(Number);
      return rows && cols && o.insert.insertTable(rows, cols);
    },
    insertChart: (v) => o.insert.insertChart(v as SlideChartKind),
    textBox: () => o.placeholders.addTextBox(),
    slideAdd: () => o.strip.add(),
    slideDuplicate: () => o.strip.duplicate(),
    slideDelete: () => o.strip.remove(),
    slideUp: () => o.strip.step(-1),
    slideDown: () => o.strip.step(1),
    slideLayout: (v) => layouts()?.children?.find((c) => c.id === v)?.run(),
  };
  const looks: Record<string, () => unknown> = {
    undo: () => history(false),
    redo: () => history(true),
    prev: () => o.go(o.current() - 1),
    next: () => o.go(o.current() + 1),
    find: o.openFind,
    copyText: o.copyText,
    thumbs: () => (o.thumbsOpen.value = !o.thumbsOpen.value),
    notes: () => (o.notesOpen.value = !o.notesOpen.value),
  };

  function onShape(id: string) {
    const s = o.cell.shape.value;
    if (!s) return;
    afterTyping(() => {
      if (id.startsWith("arrange:")) return o.arrange.move(s, id.slice(8) as ZMove);
      if (id === "shapeDuplicate") return o.objects.duplicateShape(s);
      if (id === "shapeDelete") return o.objects.deleteShape(s);
      return id === "replacePicture" ? o.objects.askPicture(s) : o.objects.editChart(s);
    });
  }

  function run(id: string, value?: string) {
    if (looks[id]) return void looks[id]();
    if (acts[id]) return afterTyping(() => acts[id](value));
    const action = ACTIONS.find((a) => `table:${a.id}` === id);
    if (action) void o.cell.run(action.id);
    else if (id.startsWith("arrange:") || ["shapeDuplicate", "shapeDelete", "replacePicture", "chartData"].includes(id)) onShape(id);
    else void o.format.run(id, value);
  }

  return { tabs, end, run };
}
