/**
 * Shared driving for the legacy `.xls` QA scenarios: the file on screen, typing into a
 * cell, the notice over the grid, and the compound-file check of the bytes on disk.
 */
import { click, press, sleep, testId, waitFor } from "./dom";
import { clickCell, grid, settle, version } from "./grid";
import { openFromTree } from "./files";
import { host } from "./host";
import { texts } from "./slides";

/** Open tabs keep their previews mounted, stacked: the ones on top are the file on screen. */
export function onTop(sel: string): HTMLElement[] {
  return Array.from(document.querySelectorAll<HTMLElement>(sel)).filter((e) => {
    const r = e.getBoundingClientRect();
    return r.width > 0 && r.height > 0 && e.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2));
  });
}

export const sheetTabs = () => onTop("[data-testid='sheet-tab']").map((e) => e.textContent?.trim() ?? "");

/** The notice over the grid on screen (it takes no pointer events, so it is found through its scroller). */
export const notice = () => onTop("[data-testid='canvas-scroller']")[0]?.closest(".canvas-body")?.querySelector<HTMLElement>("[data-testid='canvas-notice']") ?? null;

/**
 * Every wording of a text key the host accepts: the scenario does not depend on the app's
 * language. The refusal notice may show the refusal's own phrase, so the host counts that too.
 */
export const either = (key: "canvas_xls_refused" | "canvas_xls_note" | "canvas_xls_save_copy" | "canvas_xlsb_note") => new Set(host().texts(key));

/** The notice on screen when it refuses a change; an app may say more in the lines below. */
export const refusalNotice = () => (either("canvas_xls_refused").has(notice()?.firstChild?.textContent?.split("\n")[0].trim() ?? "") ? notice() : null);

/** Gives up a text that was refused: it is still in its cell, or waits in the bar under the grid. */
export function dropRefusedText(): void {
  const ed = onTop("[data-testid='canvas-cell-editor']")[0];
  if (ed) press("Escape", {}, ed);
  const discard = onTop("[data-testid='canvas-kept-discard']")[0];
  if (discard) click(discard);
}

/** Why an entry is greyed out on a file with this ending, in every wording the host accepts. */
export const offReason = (key: "binary_off_hide" | "binary_off_color" | "binary_off_table_design", ext: string) => new Set(texts(key, { ext }));

/** Row `row`'s height as the host reads the file now: its run in the sheet layout, else the default. */
export async function rowHeight(projectId: string, path: string, sheet: string, row: number): Promise<number> {
  const l = await host().layout({ projectId, path, sheet });
  return l.rows.find((r) => row >= r.first && row <= r.last)?.size ?? l.defaultRowHeight;
}

/** Opens `rel` from the tree and waits for the canvas grid on the sheet `first`, with the .xls banner. */
export async function openXls(rel: string, first: string) {
  await openFromTree(rel);
  await waitFor(() => (sheetTabs().includes(first) && onTop("[data-testid='canvas-legacy-banner']").length === 1 ? true : null), `the canvas grid with the ${first} sheet and its banner`, 20_000);
  await sleep(300);
}

/** A compound file (OLE2) starts with this signature: an .xls saved back as .xls keeps it. */
export const isCompoundFile = (b: Uint8Array) => [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1].every((x, i) => b[i] === x);

/** Types `text` into a cell the way the user does (a key opens the editor, Enter commits) and waits for the write. */
export async function typeCell(row: number, col: number, text: string) {
  await clickCell(row, col);
  const prev = version();
  press(text.startsWith("=") ? "=" : "x", {}, grid().el);
  const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
  ed.value = text;
  ed.dispatchEvent(new Event("input", { bubbles: true }));
  await sleep(100);
  press("Enter", {}, ed);
  await settle(prev, `typing ${text}`);
}

/**
 * Right-clicks the sheet tab `tab` and reads the menu row `id` (office-binary-b0: an edit the
 * binary file cannot save is greyed out with its reason as the tooltip), then closes the menu.
 */
export async function tabMenuRow(tab: HTMLElement, id: string): Promise<{ disabled: boolean; title: string }> {
  const r = tab.getBoundingClientRect();
  tab.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2, button: 2, buttons: 2 }));
  const row = await waitFor(() => document.querySelector<HTMLButtonElement>(`[data-item-id="${id}"]`), `the menu item ${id}`, 5000);
  const out = { disabled: row.disabled, title: row.title };
  press("Escape", {}, document.body);
  await waitFor(() => (document.querySelector(`[data-item-id="${id}"]`) ? null : true), "the menu to close", 3000);
  return out;
}
