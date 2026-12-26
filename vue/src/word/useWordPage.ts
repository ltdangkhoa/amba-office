/**
 * Page setup and the table of contents in the Word page view: the format bar's
 * "Page setup" button (opens `WordPageSetupDialog`) and, when the document has a table of
 * contents, its "Update table of contents" button; without one, "Insert table of contents" puts a `TOC` field
 * at the caret of the body, built from the headings (`docx_insert_toc`).
 *
 * "Add header / footer" (a menu) creates the default header or footer of the section in
 * view when the file has none (`createHeaderFooter`; a double click in the empty margin does the
 * same from `useWordStories`); `onHeaderFooter` then enters it. On a first page of a section with
 * "different first page" (`w:titlePg`) or an even page of a file with odd/even headers, the header or footer
 * made is that page's own (`first`, `even`), and in header mode the bar's "Different first page" toggle turns
 * `w:titlePg` on or off for the section in view (`docx_set_title_page`; on, the section gets empty first
 * parts so page 1 can be typed in at once).
 *
 * "Insert page number" (header mode only, never on a locked file; a bar menu and a right-click
 * submenu) writes a page number, or "Trang X / Y", at the caret of the header or footer
 * (`docx_insert_page_field`); the caret goes after it once the new layout is shown.
 *
 * Each action is one write (`useWordEditor.writePageSetup` / `writeUpdateToc`) run in
 * the typing queue (`typing.exclusive`: what was typed is written first); the pages are laid out
 * again by the editor. One undo step each: undo restores the revision snapshot
 * (`docx_revert_owner_edit`), redo runs the edit again. Refusals are shown by the editor.
 */
import { computed, ref, shallowRef, type Ref } from "vue";
import type { WordTextKey } from "./wordMessages";
import type { FormatControl } from "../format-bar";
import type { DocxPageEditResult, DocxPageReadout, DocxPageSetup, DocxHeaderFooterResult, DocxHfType, DocxPageFieldKind, DocxPageFieldResult, DocxPageLayout } from "./types";
import type { WordMenuItem, WordPort } from "./port";
import { placed } from "./placedEdit";
import type { Aim } from "./caretAim";
import { reworded, tocPut } from "./writeChanges";
import type { useWordEditor } from "./useWordEditor";
import { addressOf, isHeaderFooter, storyAt } from "./storyTarget";
import { allTables, cellOfParagraph } from "./tableTarget";
import { paragraphTexts } from "./wordDoc";

/** "Insert page number": the variants and the text each reads as (the saved results are 1). */
export const PAGE_NUMBER_KINDS: DocxPageFieldKind[] = ["page", "pageOfTotal"];

/** The text a page number of `kind` adds at the caret (`prefix` before "1 / 1"). */
export function pageNumberText(kind: DocxPageFieldKind, prefix: string): string {
  return kind === "page" ? "1" : `${prefix}1 / 1`;
}

type Params = Record<string, string | number>;

export interface WordPageOptions {
  editor: ReturnType<typeof useWordEditor>;
  /** Runs a write once typing is written (`useWordTyping.exclusive`). */
  exclusive: (job: () => Promise<unknown>) => Promise<unknown>;
  layout: Ref<DocxPageLayout | null>;
  currentPage: () => number;
  port: Pick<WordPort, "host">;
  t: (key: WordTextKey, params?: Params) => string;
  /** A header or footer was created: enter it. */
  onHeaderFooter?: (res: DocxHeaderFooterResult, aim: Aim) => void;
  /** Header/footer mode is on (the bar then offers "Different first page"). */
  inHeaderMode?: () => boolean;
  /** The caret (paragraph id, code point offset), for "Insert page number". */
  caretPosition?: () => { paragraph: number | null; offset: number | null } | null;
}

export function useWordPage(o: WordPageOptions) {
  const ed = o.editor;
  const dialogOpen = ref(false);
  const readout = shallowRef<DocxPageReadout | null>(null);
  const loading = ref(false);

  const usable = computed(() => ed.editable.value && !ed.readOnly.value);
  const tocCount = computed(() => o.layout.value?.tocCount ?? 0);

  /** Whether the page in view draws a header or footer (the menu then has nothing to add there). */
  const hasBand = (kind: "header" | "footer") => {
    const l = o.layout.value;
    const page = o.currentPage();
    return !!l && l.fragments.some((f) => f.page === page && storyAt(l, f.paragraph)?.kind === kind);
  };

  /** The header/footer set the page in view uses (0 default, 1 first, 2 even). */
  const slotType = (): DocxHfType => {
    const slot = o.layout.value?.pages[o.currentPage()]?.hfSlot ?? 0;
    return slot === 1 ? "first" : slot === 2 ? "even" : "default";
  };
  const titlePage = () => !!o.layout.value?.pages[o.currentPage()]?.titlePage;

  /** The bar's controls: page setup always, adding a header or footer, the table of contents update with a TOC. */
  const controls = computed<FormatControl[]>(() => {
    const out: FormatControl[] = [
      { kind: "separator", id: "sep-page", secondary: true },
      { kind: "button", id: "pageSetup", icon: "mdi:file-cog-outline", label: o.t("wpage_title"), disabled: !usable.value, secondary: true },
      {
        kind: "menu",
        id: "headerFooter",
        icon: "mdi:page-layout-header-footer",
        label: o.t("whf_menu"),
        disabled: !usable.value,
        secondary: true,
        options: [
          { value: "header", icon: "mdi:page-layout-header", label: o.t("whf_header"), disabled: hasBand("header") },
          { value: "footer", icon: "mdi:page-layout-footer", label: o.t("whf_footer"), disabled: hasBand("footer") },
        ],
      },
    ];
    if (o.inHeaderMode?.()) {
      out.push({ kind: "toggle", id: "titlePage", icon: "mdi:file-star-outline", label: o.t("whf_first_page"), active: titlePage(), disabled: !usable.value });
      if (!ed.locked.value) {
        out.push({
          kind: "menu",
          id: "pageNumber",
          icon: "mdi:numeric",
          label: o.t("wpgnum_insert"),
          disabled: !usable.value,
          options: PAGE_NUMBER_KINDS.map((k) => ({ value: k, icon: k === "page" ? "mdi:numeric-1-box-outline" : "mdi:book-open-page-variant-outline", label: o.t(k === "page" ? "wpgnum_page" : "wpgnum_page_of_total") })),
        });
      }
    }
    if (tocCount.value > 0) {
      out.push({ kind: "button", id: "updateToc", icon: "mdi:table-of-contents", label: o.t("wtoc_update"), disabled: !usable.value });
    } else if (!o.inHeaderMode?.()) {
      out.push({ kind: "button", id: "insertToc", icon: "mdi:table-of-contents", label: o.t("wtoc_insert"), disabled: !usable.value, secondary: true });
    }
    return out;
  });

  /** The section of the page in view, 1-based. */
  const currentSection = () => (o.layout.value?.pages[o.currentPage()]?.section ?? 0) + 1;

  /** Opens the dialog with the page of the section in view. */
  async function openDialog(): Promise<void> {
    if (!ed.editable.value) return;
    if (ed.readOnly.value) {
      ed.notify("canvas_edit_busy_notice", true);
      return;
    }
    const host = o.port.host();
    const base = ed.baseVersion();
    if (!host || !base) return;
    loading.value = true;
    try {
      readout.value = await host.pageSetup(currentSection(), base);
      dialogOpen.value = true;
    } catch (e) {
      ed.showError(e && typeof e === "object" && "kind" in e ? (e as never) : { kind: "failed", message: String(e) });
    } finally {
      loading.value = false;
    }
  }

  /** An action names its section by number: not carried out, which is said, once someone else has made or removed one. */
  function sameSections(was: DocxPageLayout | null): boolean {
    const count = (l: DocxPageLayout | null) => new Set(l?.pages.map((p) => p.section ?? 0)).size;
    const same = !was || was === o.layout.value || count(was) === count(o.layout.value);
    if (!same) ed.notify("canvas_edit_conflict", true);
    return same;
  }

  function closeDialog() {
    dialogOpen.value = false;
  }

  /** Writes `setup` (one undo step); the dialog closes when it went through. */
  async function apply(setup: DocxPageSetup): Promise<boolean> {
    let ok = false;
    const was = o.layout.value;
    await o.exclusive(async () => {
      if (!sameSections(was)) return;
      const res = await ed.writePageSetup(setup);
      if (!res) return;
      ok = true;
      if (res.revisionId) ed.push({ kind: "page", setup, revisionId: res.revisionId });
    });
    if (ok) closeDialog();
    return ok;
  }

  /** Updates the table of contents (one undo step). */
  async function updateToc(): Promise<boolean> {
    if (!ed.editable.value) return false;
    if (ed.readOnly.value) {
      ed.notify("canvas_edit_busy_notice", true);
      return false;
    }
    let ok = false;
    await o.exclusive(async () => {
      const res = await ed.writeUpdateToc();
      if (!res) return;
      ok = true;
      if (res.revisionId) ed.push({ kind: "toc", revisionId: res.revisionId });
    });
    return ok;
  }

  /** Inserts a table of contents at the caret of the body (one undo step); refused in a header, footer or table. */
  async function insertToc(): Promise<boolean> {
    if (!ed.editable.value) return false;
    if (ed.readOnly.value) {
      ed.notify("canvas_edit_busy_notice", true);
      return false;
    }
    let ok = false;
    await o.exclusive(async () => {
      const pos = o.caretPosition?.();
      const l = o.layout.value;
      if (!pos || pos.paragraph === null || pos.offset === null || !l) return ed.notify("wimg_need_caret", true);
      const id = pos.paragraph;
      if (storyAt(l, id)) return ed.notify("wtoc_need_body", true);
      if (cellOfParagraph(allTables(l), id)) return ed.notify("wtoc_in_table", true);
      const offset = pos.offset;
      const expected = paragraphTexts(l).get(id)?.text ?? "";
      const write = () =>
        ed.writeOwner<DocxPageEditResult>(
          placed([id], (host, base) => host.insertToc(id, expected, offset, base)),
          () => null,
          false,
          false,
          ed.tocRefusal,
          () => tocPut(id, expected, offset),
        );
      const res = await write();
      if (!res) return;
      ok = true;
      if (res.revisionId) ed.push({ kind: "owner", again: write, revisionId: res.revisionId, at: { paragraph: id, offset } });
    });
    return ok;
  }

  /** Creates the default header or footer of `section` (1-based; one undo step) and enters it. */
  async function createHeaderFooter(kind: "header" | "footer", section: number = currentSection(), type: DocxHfType = slotType()): Promise<boolean> {
    if (!ed.editable.value) return false;
    if (ed.readOnly.value) {
      ed.notify("canvas_edit_busy_notice", true);
      return false;
    }
    let ok = false;
    const was = o.layout.value;
    await o.exclusive(async () => {
      if (!sameSections(was)) return;
      const aim = ed.aims.who();
      const { paragraph = null, offset = null } = o.caretPosition?.() ?? {};
      const res = await ed.writeHeaderFooter(kind, section, type);
      if (!res) return;
      ok = true;
      if (res.revisionId) ed.push({ kind: "hf", hfKind: kind, section, hfType: type, revisionId: res.revisionId, ...(paragraph !== null && offset !== null ? { at: { paragraph, offset } } : {}) });
      o.onHeaderFooter?.(res, aim);
    });
    return ok;
  }

  /** Turns "different first page" of the section in view on or off (one undo step). */
  async function setTitlePage(on: boolean = !titlePage()): Promise<boolean> {
    if (!ed.editable.value) return false;
    if (ed.readOnly.value) {
      ed.notify("canvas_edit_busy_notice", true);
      return false;
    }
    const section = currentSection();
    let ok = false;
    const was = o.layout.value;
    await o.exclusive(async () => {
      if (!sameSections(was)) return;
      const res = await ed.writeTitlePage(section, on);
      if (!res) return;
      ok = true;
      if (res.revisionId) ed.push({ kind: "titlePage", section, on, revisionId: res.revisionId });
      ed.notify(on ? "whf_first_on" : "whf_first_off");
    });
    return ok;
  }

  /** Inserts a page number of `kind` at the caret of a header or footer (one undo step); the caret goes after it. */
  async function insertPageNumber(kind: DocxPageFieldKind): Promise<boolean> {
    if (!ed.editable.value || ed.locked.value) return false;
    if (ed.readOnly.value) {
      ed.notify("canvas_edit_busy_notice", true);
      return false;
    }
    let ok = false;
    await o.exclusive(async () => {
      const pos = o.caretPosition?.();
      const l = o.layout.value;
      if (!pos || pos.paragraph === null || pos.offset === null || !l) return ed.notify("wimg_need_caret", true);
      const id = pos.paragraph;
      const at = addressOf(l, id);
      if (!isHeaderFooter(storyAt(l, id)) || !at.target) return ed.notify("wpgnum_need_hf", true);
      const target = at.target;
      const offset = pos.offset;
      const expected = paragraphTexts(l).get(id)?.text ?? "";
      const prefix = o.t("wpgnum_prefix");
      const after = offset + Array.from(pageNumberText(kind, prefix)).length;
      const write = () =>
        ed.writeOwner<DocxPageFieldResult>(placed([id], (host, base) => host.insertPageField(target, at.paragraph, offset, expected, kind, prefix, base)), () => ({ paragraph: id, offset: after }), false, false, undefined, () => reworded(id));
      const res = await write();
      if (!res) return;
      ok = true;
      if (res.revisionId) ed.push({ kind: "owner", again: write, revisionId: res.revisionId, at: { paragraph: id, offset } });
    });
    return ok;
  }

  /** The right-click menu's "Insert page number" submenu: header/footer mode only, never on a locked file. */
  function menuItems(): WordMenuItem[] {
    if (!o.inHeaderMode?.() || !ed.editable.value || ed.locked.value) return [];
    const can = usable.value;
    return [
      {
        id: "insert-page-number",
        label: o.t("wpgnum_insert"),
        icon: "mdi:numeric",
        disabled: !can,
        separatorBefore: true,
        run: () => {},
        children: PAGE_NUMBER_KINDS.map((k) => ({ id: `insert-page-number-${k}`, label: o.t(k === "page" ? "wpgnum_page" : "wpgnum_page_of_total"), disabled: !can, run: () => void insertPageNumber(k) })),
      },
    ];
  }

  /** A control of the bar was picked. */
  function run(id: string, value?: string): Promise<unknown> {
    if (id === "headerFooter") return value === "header" || value === "footer" ? createHeaderFooter(value) : Promise.resolve(false);
    if (id === "pageNumber") return value === "page" || value === "pageOfTotal" ? insertPageNumber(value) : Promise.resolve(false);
    if (id === "titlePage") return setTitlePage();
    if (id === "insertToc") return insertToc();
    return id === "updateToc" ? updateToc() : openDialog();
  }

  return { controls, dialogOpen, readout, loading, currentSection, openDialog, closeDialog, apply, updateToc, insertToc, createHeaderFooter, setTitlePage, insertPageNumber, menuItems, slotType, run };
}
