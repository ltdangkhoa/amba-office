/**
 * The link of a button, shape, picture, connector or group on the sheet:
 *
 * - the object's right-click menu gets "Link…" (no link yet) or "Edit link…" and "Remove link"
 *   (it has one); never on a chart, and off on .xls and .xlsb, which cannot save it;
 * - `SheetDrawingLinkDialog` takes a web address or a place in the file (a sheet and cell, or a
 *   defined name) and an optional tooltip, prefilled from the current link;
 * - each save is one write (`setDrawingLink`) and one undo step; the reload after it gives the grid
 *   the new link. A link the crate refuses (`bad_link`) shows its reason inside the dialog.
 */
import { shallowRef } from "vue";
import { placeHolds, writePlace, type DrawingLinkInput, type EditTransport, type EditWriter, type GridChart, type SheetDrawingLink, type WritePlace } from "amba-office-render";
import type { SheetFileInfo, SheetMenuItem, SheetTextKey, SheetTextParams } from "./sheetEditPorts";

/** What the dialog edits. `sheet` "" with `mode` "place" means a defined name (typed in `name`). */
export interface SheetLinkForm {
  mode: "url" | "place";
  url: string;
  sheet: string;
  cell: string;
  name: string;
  tooltip: string;
}

/** The dialog while it is open. */
export interface SheetLinkDialogState {
  anchor: number;
  /** The drawing's name, in the title. */
  title: string;
  form: SheetLinkForm;
  /** The object has a link now: the dialog offers Remove. */
  hasLink: boolean;
  /** An inline problem with the typed link (from the dialog's own check or the crate's `bad_link`). */
  error: string;
}

const CELL = /^\$?[A-Za-z]{1,3}\$?\d{1,7}(?::\$?[A-Za-z]{1,3}\$?\d{1,7})?$/;
const LOCATION = /^(?:'((?:[^']|'')+)'|([^'!]+))!(.+)$/;

/** `'Sheet 2'`, with a quote inside the name doubled. */
export const quoteSheet = (sheet: string): string => `'${sheet.replace(/'/g, "''")}'`;

/** The dialog's fields for a drawing's current link (`link` undefined: a new one on `current`'s sheet). */
export function drawingLinkForm(link: SheetDrawingLink | undefined, current: string): SheetLinkForm {
  const form: SheetLinkForm = { mode: "url", url: "", sheet: current, cell: "A1", name: "", tooltip: link?.tooltip ?? "" };
  if (link?.url) return { ...form, url: link.url };
  const loc = link?.location?.replace(/^#/, "");
  if (!loc) return form;
  const m = LOCATION.exec(loc);
  if (m && CELL.test(m[3])) return { ...form, mode: "place", sheet: (m[1] ?? m[2]).replace(/''/g, "'"), cell: m[3].replace(/\$/g, "") };
  if (CELL.test(loc)) return { ...form, mode: "place", cell: loc.replace(/\$/g, "") };
  return { ...form, mode: "place", sheet: "", name: loc };
}

/** The link to write for `form`, or the key of what is wrong with it. */
export function drawingLinkInput(form: SheetLinkForm): { link: DrawingLinkInput } | { error: SheetTextKey } {
  const tooltip = form.tooltip.trim();
  const extra = tooltip ? { tooltip } : {};
  if (form.mode === "url") {
    const url = form.url.trim();
    return url ? { link: { url, ...extra } } : { error: "canvas_dlink_url_empty" };
  }
  if (!form.sheet) {
    const name = form.name.trim().replace(/^#/, "");
    return name ? { link: { location: name, ...extra } } : { error: "canvas_dlink_name_empty" };
  }
  const cell = form.cell.trim();
  return CELL.test(cell) ? { link: { location: `${quoteSheet(form.sheet)}!${cell.toUpperCase()}`, ...extra } } : { error: "canvas_dlink_cell_invalid" };
}

/** The crate's refusal of an unusable link (`DrawingLinkError::BadLink`), without its prefix; null for other messages. */
export const badLinkReason = (message: string): string | null => /bad drawing link: ?/i.test(message) ? message.replace(/^.*bad drawing link: ?/i, "") : null;

export interface SheetDrawingLinkEditOptions {
  transport: Required<Pick<EditTransport, "setDrawingLink" | "revertOwnerEdit">>;
  writer: EditWriter;
  file: Pick<SheetFileInfo, "binaryExt">;
  sheetName: () => string | undefined;
  /** What the file is now: a dialog open while it changed is refused (`WritePlaceOptions.fileMark`). */
  fileMark?: () => string;
  /** The tab names of the workbook, for the sheet picker. */
  sheetNames: () => readonly string[];
  /** The host can write links, and the file may be edited at all. */
  editable: () => boolean;
  /** Nothing else is writing or being typed right now. */
  canEdit: () => boolean;
  /** Why a menu entry did nothing (the open dialog says it itself). */
  notify?: (key: SheetTextKey) => void;
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
}

export function useSheetDrawingLinkEdit(o: SheetDrawingLinkEditOptions) {
  const dialog = shallowRef<SheetLinkDialogState | null>(null);
  /** The drawing the dialog is for. */
  let current: GridChart | null = null;
  /** Where the dialog was opened: its save goes there, whatever sheet is shown by then. */
  let openAt: WritePlace | undefined;

  /** Writes `link` (null removes it) on drawing `c`; true when written. */
  async function write(c: GridChart, link: DrawingLinkInput | null, refused?: (message: string) => boolean): Promise<boolean> {
    // From the menu, or from the open dialog, which says why nothing was written.
    const at = (c === current && openAt) || writePlace(o);
    const { sheet } = at;
    if (!sheet) return false;
    const held = placeHolds(o, at);
    if (!held || !o.canEdit()) {
      const why = held ? "canvas_edit_busy_notice" : "canvas_edit_conflict";
      if (dialog.value) dialog.value = { ...dialog.value, error: o.text(why) };
      else o.notify?.(why);
      return false;
    }
    const send = () => o.writer.send((base) => o.transport.setDrawingLink(sheet, c.anchor, link, base), undefined, refused);
    const res = await send();
    if (!res) return false;
    let revision = res.revisionId;
    if (revision) {
      o.writer.record({
        sheet,
        cells: [],
        replay: async (side) => {
          if (side === "before") {
            const id = revision;
            return !!(id && (await o.writer.send((base) => o.transport.revertOwnerEdit(id, base))));
          }
          const r = await send();
          if (r) revision = r.revisionId;
          return !!r;
        },
      });
    }
    return true;
  }

  function open(c: GridChart) {
    if (!o.canEdit()) return o.notify?.("canvas_edit_busy_notice");
    dialog.value = { anchor: c.anchor, title: c.name, form: drawingLinkForm(c.link, o.sheetName() ?? ""), hasLink: !!c.link, error: "" };
    current = c;
    openAt = writePlace(o);
  }
  const close = () => {
    dialog.value = null;
    current = null;
  };

  /** Saves the dialog's form; the dialog closes when written, else shows what is wrong. */
  async function save(form: SheetLinkForm): Promise<boolean> {
    const d = dialog.value;
    const c = current;
    if (!d || !c) return false;
    const input = drawingLinkInput(form);
    if ("error" in input) {
      dialog.value = { ...d, form, error: o.text(input.error) };
      return false;
    }
    const ok = await write(c, input.link, (message) => {
      const reason = badLinkReason(message);
      if (reason === null) return false;
      dialog.value = { ...d, form, error: o.text("canvas_dlink_bad", { reason }) };
      return true;
    });
    if (ok) close();
    return ok;
  }

  /** Removes the link of `c` (from the menu or the dialog). */
  async function remove(c: GridChart | null = current): Promise<boolean> {
    if (!c) return false;
    const ok = await write(c, null);
    if (ok) close();
    return ok;
  }

  /** The link items of the right-click menu of drawing `c`; null on a chart or an object that cannot be addressed. */
  function menuItems(c: GridChart): SheetMenuItem[] | null {
    if (c.kind === "chart" || c.anchor < 0 || !o.editable()) return null;
    const off = o.file.binaryExt() ? { disabled: true, hint: o.text("canvas_xls_refused") } : {};
    return c.link
      ? [
          { id: "drawing-link-edit", label: o.text("canvas_dlink_edit"), icon: "mdi:link-variant", ...off, run: () => open(c) },
          { id: "drawing-link-remove", label: o.text("canvas_dlink_remove"), icon: "mdi:link-variant-off", ...off, run: () => void remove(c) },
        ]
      : [{ id: "drawing-link-add", label: o.text("canvas_dlink_add"), icon: "mdi:link-variant", ...off, run: () => open(c) }];
  }

  return { dialog, menuItems, open, save, remove, close, sheetNames: o.sheetNames };
}

export type SheetDrawingLinkEdit = ReturnType<typeof useSheetDrawingLinkEdit>;
