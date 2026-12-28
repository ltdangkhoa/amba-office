/** The Word toolbar: which command is in which tab, in what order, and what goes first when the window is narrow. */
import { computed } from "vue";
import type { FormatControl } from "../format-bar";
import { modKey } from "../format-bar";
import { useOfficeI18n } from "../i18n";
import { grouped, type ToolCommand, type ToolTab } from "../tool-tabs";
import type { useWordComments } from "./useWordComments";
import type { useWordEditor } from "./useWordEditor";
import type { useWordFormat } from "./useWordFormat";
import type { useWordImage } from "./useWordImage";
import type { useWordNotes } from "./useWordNotes";
import type { useWordPage } from "./useWordPage";
import type { useWordReview } from "./useWordReview";
import type { useWordTable } from "./useWordTable";
import type { useWordTyping } from "./useWordTyping";
import type { WordTextKey } from "./wordMessages";

export interface WordToolsOptions {
  editor: ReturnType<typeof useWordEditor>;
  typing: Pick<ReturnType<typeof useWordTyping>, "undo" | "redo" | "canUndo" | "canRedo" | "composition">;
  /** Keys go to the pages: undo waits for what is typed. */
  typingOn: () => boolean;
  fmt: ReturnType<typeof useWordFormat>;
  table: ReturnType<typeof useWordTable>;
  page: ReturnType<typeof useWordPage>;
  image: ReturnType<typeof useWordImage>;
  notes: ReturnType<typeof useWordNotes>;
  comments: ReturnType<typeof useWordComments>;
  review: ReturnType<typeof useWordReview>;
  t: (key: WordTextKey) => string;
  sidebarOpen: () => boolean;
  toggleSidebar: () => void;
  openFind: () => void;
  /** The zoom is in the host's header. */
  zoomElsewhere: () => boolean;
  /** The host saves the document as a PDF; `exporting`: it does so now. */
  pdf?: () => { exporting: boolean } | null;
  exportPdf?: () => void;
}

/** The table menu's entries that have a button of their own in the Table tab, by the button's id. */
const TABLE_BUTTONS: Record<string, string> = {
  tableRowAbove: "rowAbove",
  tableRowBelow: "rowBelow",
  tableColLeft: "colLeft",
  tableColRight: "colRight",
  tableRowDelete: "rowDelete",
  tableColDelete: "colDelete",
  tableMerge: "merge",
  tableSplit: "split",
};
const TABLE_IDS = new Set(["table", "tableShade", "pageBreak", "insertTable"]);
const PAGE_IDS = new Set(["pageSetup", "updateToc", "insertToc", "headerFooter", "titlePage", "pageNumber"]);

/** Home, group by group; the number says how long a command stays in a narrow bar. */
const HOME: Array<Array<[id: string, fold: number | false]>> = [
  [["font", 100], ["size", 90]],
  [["bold", false], ["italic", false], ["underline", false], ["strike", 10], ["fontColor", 60], ["fill", 50]],
  [["align", 70], ["bullets", 65], ["numbering", 65], ["numberKind", 20], ["indentLess", 30], ["indentMore", 30], ["spacing", 40]],
  [["style", 80]],
];

export function useWordTools(o: WordToolsOptions) {
  const { t: office } = useOfficeI18n();
  const mac = modKey() === "⌘";
  const alt = (key: string) => (mac ? `⌥⌘${key}` : `Ctrl+Alt+${key}`);

  /** The editor's controls by id; none of them can be used while another writer has the file. */
  const known = computed(() => {
    const busy = o.fmt.disabled.value;
    const all: FormatControl[] = [...o.fmt.controls.value, ...o.table.controls.value, ...o.image.controls.value, ...o.page.controls.value];
    return new Map(all.flatMap((c) => (c.kind === "separator" ? [] : [[c.id, busy ? { ...c, disabled: true } : c] as const])));
  });
  const take = (list: Array<[string, (number | false)?]>): ToolCommand[] =>
    list.flatMap(([id, fold]) => {
      const c = known.value.get(id);
      return c ? [{ ...c, fold }] : [];
    });

  const home = (): ToolCommand[][] => [
    // As the keys: they wait for a write on its way, so they are there while the file is busy too. Grey only when
    // it is certain that there is nothing to undo or redo.
    [
      { kind: "button", id: "undo", icon: "mdi:undo", label: office("tool_undo"), shortcut: mac ? "⌘Z" : "Ctrl+Z", disabled: !o.typing.canUndo.value, fold: false },
      { kind: "button", id: "redo", icon: "mdi:redo", label: office("tool_redo"), shortcut: mac ? "⌘⇧Z" : "Ctrl+Y", disabled: !o.typing.canRedo.value, fold: false },
    ],
    ...HOME.map(take),
  ];
  const insert = (): ToolCommand[][] => {
    const off = o.fmt.disabled.value;
    return [
      take([["insertTable", 90], ["insertImage", 80]]),
      take([["pageBreak", 70], ["insertToc", 40], ["updateToc", 40]]),
      [
        { kind: "button", id: "footnote", icon: "mdi:format-superscript", label: o.t("wnote_insert_footnote"), shortcut: alt("F"), disabled: off, fold: 30 },
        { kind: "button", id: "endnote", icon: "mdi:note-text-outline", label: o.t("wnote_insert_endnote"), shortcut: alt("D"), disabled: off, fold: 30 },
      ],
      [{ kind: "button", id: "comment", icon: "mdi:comment-plus-outline", label: o.t("wcm_add"), shortcut: alt("M"), disabled: off, fold: 60 }],
    ];
  };
  const table = (): ToolCommand[][] => {
    const menu = known.value.get("table");
    const entry = (id: string, fold: number): ToolCommand[] => {
      const item = menu?.kind === "menu" ? menu.options.find((x) => x.value === TABLE_BUTTONS[id]) : undefined;
      return item ? [{ kind: "button", id, icon: item.icon ?? "mdi:table", label: item.label, disabled: menu!.disabled || item.disabled, fold }] : [];
    };
    return [
      ["tableRowAbove", "tableRowBelow", "tableColLeft", "tableColRight"].flatMap((id) => entry(id, 60)),
      ["tableRowDelete", "tableColDelete"].flatMap((id) => entry(id, 50)),
      ["tableMerge", "tableSplit"].flatMap((id) => entry(id, 40)),
      take([["tableShade", 45], ["table", 100]]),
    ];
  };
  const view = (): ToolCommand[][] => {
    const { review, comments } = o;
    const pdf = o.pdf?.();
    const changes: ToolCommand[] = [
      { kind: "custom", id: "markup", label: o.t("word_review_markup"), fold: 40 },
      { kind: "toggle", id: "changes", testid: "word-review-toggle", icon: "mdi:file-document-edit-outline", label: o.t("word_review_open"), active: review.paneOpen.value, fold: 50 },
    ];
    return [
      [{ kind: "toggle", id: "pages", testid: "word-pages-sidebar-toggle", icon: "mdi:page-layout-sidebar-left", label: o.t("word_pages_sidebar"), active: o.sidebarOpen(), fold: 80 }],
      [
        ...(review.hasChanges.value || review.paneOpen.value ? changes : []),
        ...(comments.threads.value.length
          ? [{ kind: "toggle" as const, id: "comments", testid: "word-comments-toggle", icon: "mdi:comment-text-multiple-outline", label: o.t("wcm_toggle"), active: comments.shown.value, fold: 60 }]
          : []),
      ],
      o.zoomElsewhere() ? [] : [{ kind: "custom", id: "zoom", label: office("tool_zoom"), fold: 90 }],
      pdf ? [{ kind: "button", id: "exportPdf", testid: "word-export-pdf", icon: "mdi:file-pdf-box", label: o.t("word_export_pdf"), disabled: pdf.exporting, fold: 70 }] : [],
    ];
  };

  const tabs = computed<ToolTab[]>(() => {
    const edits: ToolTab[] = [
      { id: "home", label: office("tool_tab_home"), controls: grouped("home", home()), help: `${o.t("wfmt_help")} ${o.t("wlist_tip")}` },
      { id: "insert", label: office("tool_tab_insert"), controls: grouped("insert", insert()), help: `${o.t("wtbl_tip")} ${o.t("wimg_tip")}` },
      { id: "page", label: office("tool_tab_page"), controls: grouped("page", [take([["pageSetup", 80], ["headerFooter", 90]]), take([["titlePage", 60], ["pageNumber", 70]])]) },
    ];
    return [
      ...(o.fmt.visible.value ? edits : []),
      { id: "view", label: office("tool_tab_view"), controls: grouped("view", view()), help: `${o.t("word_review_markup_tip")} ${o.t("wcm_tip")}` },
      ...(o.fmt.visible.value && o.table.shown.value ? [{ id: "table", label: office("tool_tab_table"), context: true, controls: grouped("table", table()), help: o.t("wtbl_tip") }] : []),
    ];
  });
  const end = computed<ToolCommand[]>(() => [{ kind: "button", id: "find", testid: "word-pages-find-open", icon: "mdi:magnify", label: o.t("canvas_menu_find"), shortcut: mac ? "⌘F" : "Ctrl+F" }]);

  /** What ⌘Z and ⌘⇧Z do: they too leave a syllable that is still being composed alone. */
  function history(id: "undo" | "redo") {
    if (o.typingOn() && o.typing.composition.value) return;
    void (o.typingOn() ? o.typing : o.editor)[id]();
  }

  function run(id: string, value?: string) {
    if (id === "undo" || id === "redo") history(id);
    else if (id === "find") o.openFind();
    else if (id === "footnote" || id === "endnote") void o.notes.insert(id);
    else if (id === "comment") o.comments.startAdd();
    else if (id === "exportPdf") o.exportPdf?.();
    else if (id === "pages") o.toggleSidebar();
    else if (id === "changes") o.review.paneOpen.value = !o.review.paneOpen.value;
    else if (id === "comments") o.comments.toggle();
    else if (id in TABLE_BUTTONS) void o.table.run("table", TABLE_BUTTONS[id]);
    else if (o.image.run(id)) return;
    else if (PAGE_IDS.has(id)) void o.page.run(id, value);
    else if (TABLE_IDS.has(id)) void o.table.run(id, value);
    else void o.fmt.run(id, value);
  }

  return { tabs, end, run };
}
