/**
 * Shared driving for the scenarios of tables: the layout's tables,
 * the cells shown, a write and its ⌘Z chain, the cell menu (submenus included) and the
 * prompt dialogs.
 */
import { click, frames, sleep, waitFor } from "./dom";
import { menuItem } from "./cellMenu";
import { waitDialog } from "./dialog";
import { fileBytes, sameBytes, zipPart } from "./files";
import { cellPoint, displayed, grid, gridKey, sameRect, settle, version } from "./grid";
import type { StepContext } from "./harness";
import { host, type QaTable } from "./host";

export type Rect = { firstRow: number; firstCol: number; lastRow: number; lastCol: number };
export const rect = (firstRow: number, firstCol: number, lastRow: number, lastCol: number): Rect => ({ firstRow, firstCol, lastRow, lastCol });
export const show = (r: Rect | undefined) => (r ? `${r.firstRow},${r.firstCol}→${r.lastRow},${r.lastCol}` : "none");

/** The file the scenario drives (project id, relative and absolute path). */
export const BOOK = { projectId: "", file: "", abs: "" };

export async function tablesOn(sheet: string): Promise<QaTable[]> {
  const l = await host().layout({ projectId: BOOK.projectId, path: BOOK.file, sheet });
  return l.tables ?? [];
}

export const tableOf = async (name: string, sheet: string) => (await tablesOn(sheet)).find((t) => t.name === name);

/** Waits until table `name` on `sheet` passes `ok`; gives back what it reads last. */
export async function tableWhen(name: string, sheet: string, ok: (t: QaTable | undefined) => boolean, what: string, timeout = 8000): Promise<QaTable | undefined> {
  return waitFor(async () => {
    const t = await tableOf(name, sheet);
    return ok(t) ? { t } : null;
  }, what, timeout)
    .then((r) => r.t)
    .catch(() => tableOf(name, sheet));
}

/** Waits until table `name` is on `want`. */
export const tableIs = (name: string, sheet: string, want: Rect) => tableWhen(name, sheet, (t) => !!t && sameRect(t.range, want), `${name} on ${show(want)}`);

export async function text(sheet: string, row: number, col: number): Promise<string> {
  const cells = await displayed({ projectId: BOOK.projectId, path: BOOK.file, sheet }, row, col, 1, 1);
  return [...cells.values()][0]?.text ?? "";
}

/** Waits until (row, col) shows `want`; gives back what it shows last. */
export async function shows(sheet: string, row: number, col: number, want: string, timeout = 6000): Promise<string> {
  return waitFor(async () => ((await text(sheet, row, col)) === want ? want : null), `${want} at row ${row + 1}, col ${col + 1}`, timeout).catch(() => text(sheet, row, col));
}

/** The formula the sheet XML `part` gives cell `at` ("" without one). */
export async function formulaOf(at: string, part: string): Promise<string> {
  const xml = (await zipPart(BOOK.abs, part)) ?? "";
  const m = new RegExp(`<c r="${at}"[^>]*>([\\s\\S]*?)</c>`).exec(xml);
  return /<f[^>]*>([^<]*)<\/f>/.exec(m?.[1] ?? "")?.[1] ?? "";
}

export async function wrote(what: string, act: () => Promise<void> | void) {
  const prev = version();
  await act();
  await settle(prev, what);
}

/** ⌘Z `n` times, each waiting for its write, then the file must be `before` byte for byte. */
export async function undoAll(s: StepContext, n: number, before: Uint8Array) {
  for (let i = 0; i < n; i++) await wrote(`⌘Z #${i + 1}`, () => gridKey("z", { meta: true }));
  await sleep(300);
  s.check(sameBytes(await fileBytes(BOOK.abs), before), `${n} × ⌘Z give back the file byte for byte`);
}

/** Right-clicks (row, col) and gives back the menu item `id` (opening its submenus). */
export async function menuAt(row: number, col: number, id: string): Promise<HTMLElement> {
  const pt = cellPoint(row, col);
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: pt.x, clientY: pt.y, button: 2, buttons: 2 }));
  return menuItem(id);
}

export const isOff = (item: HTMLElement) => item.hasAttribute("disabled") || item.getAttribute("aria-disabled") === "true";

/** Right-clicks (row, col) and clicks the enabled menu item `id`. */
export async function cellMenu(row: number, col: number, id: string) {
  const item = await menuAt(row, col, id);
  if (isOff(item)) throw new Error(`${id} is disabled`);
  click(item);
}

/** A menu write: right-click (row, col), pick `id`, wait for the write. */
export const menuWrite = (row: number, col: number, id: string) => wrote(id, () => cellMenu(row, col, id));

/** The open prompt's text field and check box. */
export async function promptFields(what: string): Promise<{ input: HTMLInputElement; check: HTMLInputElement | null; text: string }> {
  const d = await waitDialog(what);
  const input = d.el.querySelector<HTMLInputElement>('[data-testid="confirm-dialog-input"]');
  if (!input) throw new Error(`${what} has no text field`);
  return { input, check: d.el.querySelector<HTMLInputElement>('[data-testid="confirm-dialog-check"]'), text: d.text };
}

/** Types `value` into a prompt's field as a person would. */
export async function setField(input: HTMLInputElement, value: string) {
  input.focus();
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  await frames(2);
}

/** Sets a prompt's check box. */
export async function setCheck(box: HTMLInputElement, on: boolean) {
  if (box.checked === on) return;
  box.checked = on;
  box.dispatchEvent(new Event("change", { bubbles: true }));
  await frames(2);
}
