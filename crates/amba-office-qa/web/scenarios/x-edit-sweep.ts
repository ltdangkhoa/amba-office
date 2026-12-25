/**
 * The editing sweep: how well ordinary editing works in workbooks that look like real ones. The
 * made-up corpus (`xlsx-edit-*` fixtures, 15 mixed Vietnamese workbooks, `src/fixtures/edit_books.rs`)
 * is opened one workbook per step; on a sample of cells per sheet (capped, the cap is logged:
 * formula, number and text cells spread over the sheet, plus one empty cell) a person types a
 * value, types a formula, edits a formula, clears (Delete), fills down with the handle, cuts and
 * pastes, copies and pastes, inserts and deletes a row and a column, sorts, turns the filter on,
 * and applies bold and a number format from the format bar; ⌘Z follows every change. Each action
 * is recorded as done / refused-specific (a warning notice that says why, e.g. a sort refused over
 * a table) / refused-generic (an empty "not saved", busy or conflict notice) / nothing (silent) /
 * error (the driver could not do it) / not-restored (⌘Z left the file different), and the office
 * verifier checks the file after every change. Every action goes to `metrics.rows`;
 * `metrics.summary` has the totals, by action and by reason. A red step is a generic, silent,
 * error or not-restored case; specific refusals are known-fail (counted, not red). A whole run
 * takes long: its limit is in `runner/limits.json`.
 */
import { byTestId, click, drag, frames, press, sleep, testId, waitFor } from "../dom";
import { menuItem } from "../cellMenu";
import { shownDialog } from "../dialog";
import { officeVerify, openFromTree, projectWith, zipPart } from "../files";
import { cellPoint, clickCell, displayed, engineFormat, grid, gridKey, pickControl, pressControl, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";

/** The corpus: fixture names (`xlsx-edit-<name>`), see `src/fixtures/edit_books.rs`. */
const BOOKS = ["ban-hang", "so-quy", "bctc", "luong", "ton-kho", "cong-no", "ngan-sach", "bang-gia", "cham-cong", "du-an", "kpi", "so-cai-12-thang", "hoa-don", "nhat-ky-dai", "excel-bloat"];
const ENV = ((import.meta as unknown as { env?: Record<string, string> }).env ?? {}) as Record<string, string>;
/** Cells swept per sheet (formula, number, text and one empty cell) and per workbook. */
const CAP = Number(ENV.VITE_XSWEEP_CAP) || 6;
const CAP_BOOK = Number(ENV.VITE_XSWEEP_CAP_BOOK) || 14;
const ONLY = (ENV.VITE_XSWEEP_BOOKS ?? "").split(",").filter(Boolean);

type Result = "done" | "refused-specific" | "refused-generic" | "nothing" | "error" | "not-restored";
interface Outcome {
  action: string;
  result: Result;
  reason?: string;
  detail?: string;
  /** The Office verifier's problems after the change. */
  verifier?: string[];
  /** ⌘Z left the same cells but other bytes. */
  bytesDiffer?: boolean;
}
type Kind = "formula" | "number" | "text" | "empty";
interface Sample {
  row: number;
  col: number;
  kind: Kind;
}
interface Row extends Outcome {
  book: string;
  sheet: string;
  cell: string;
  kind: Kind;
}

const A1 = (row: number, col: number) => {
  let n = col + 1;
  let s = "";
  while (n > 0) {
    s = String.fromCharCode(65 + ((n - 1) % 26)) + s;
    n = Math.floor((n - 1) / 26);
  }
  return `${s}${row + 1}`;
};
const colNum = (letters: string) => Array.from(letters).reduce((n, ch) => n * 26 + ch.charCodeAt(0) - 64, 0) - 1;
const unescapeXml = (x: string) => x.replace(/&apos;/g, "'").replace(/&quot;/g, '"').replace(/&gt;/g, ">").replace(/&lt;/g, "<").replace(/&amp;/g, "&");
const FAMILY = /(data validations?|conditional formats?|merged cells?|style changed \(\w+\)|unexpected cell|hyperlinks?|defined names?|tables?|comments?|autofilter|charts?|formula)/i;
const norm = (t: string) => (/outside the requested change/.test(t) ? `verification failed: ${FAMILY.exec(t.replace(/^.*?outside the requested change: /, ""))?.[1] ?? "other"}` : norm0(t));
const norm0 = (t: string) => t.replace(/\$?[A-Z]{1,3}\$?\d+(:\$?[A-Z]{1,3}\$?\d+)?/g, "<ref>").replace(/\d+/g, "N").replace(/\s+/g, " ").trim().slice(0, 140);

// ─── Notices ───

interface Notice {
  text: string;
  warn: boolean;
}
const seen: Notice[] = [];
let shown = "";

/** What the sheet says of a copy or a cut alone: it tells nothing about the paste that follows, which is
 * judged by its own write or notice. (A hidden window's clipboard refuses every copy.) */
const ofCopy = (text: string) =>
  ["canvas_copied", "canvas_cut_ready", "canvas_copy_here_only"].flatMap((k) => host().texts(k)).some((t) => {
    const [head, ...rest] = t.split(/\{\w+\}/).map((x) => x.trim());
    return text.startsWith(head) && rest.every((x) => text.includes(x));
  });

/** Records every notice the grid shows (text and tone) as it appears. */
function watchNotices() {
  const w = window as unknown as { __xsweepObs?: MutationObserver };
  if (w.__xsweepObs) return;
  const scan = () => {
    const els = Array.from(document.querySelectorAll<HTMLElement>('[data-testid="canvas-notice"]'));
    const el = els[els.length - 1];
    const text = (el?.textContent ?? "").trim();
    if (text && ofCopy(text)) {
      shown = text;
      return;
    }
    if (text && (text !== shown || !seen.length)) seen.push({ text, warn: el.classList.contains("warn") });
    else if (text && el.classList.contains("warn")) {
      const last = seen[seen.length - 1];
      if (last && last.text === text) last.warn = true;
    }
    shown = text;
  };
  w.__xsweepObs = new MutationObserver(scan);
  w.__xsweepObs.observe(document.body, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ["class"] });
}

const failPrefix = () => host().texts("canvas_edit_failed").map((s) => s.replace("{error}", "").trim());
const busy = () => host().texts("canvas_edit_busy_notice");
const conflict = () => host().texts("canvas_edit_conflict");

/** What a warning notice means: a refusal that says why, or a generic one. */
function classify(n: Notice): { result: Result; reason: string; detail?: string } {
  const pre = failPrefix().find((p) => n.text.startsWith(p));
  if (pre) {
    const err = n.text.slice(pre.length).trim();
    if (err.length < 4 || /^(no file version|error|failed|unknown|internal|filter values)$/i.test(err)) return { result: "refused-generic", reason: "not-saved", detail: err };
    return { result: "refused-specific", reason: norm(err), detail: err.slice(0, 160) };
  }
  if (busy().includes(n.text)) return { result: "refused-generic", reason: "busy" };
  if (conflict().includes(n.text)) return { result: "refused-generic", reason: "conflict" };
  return { result: "refused-specific", reason: norm(n.text), detail: n.text.slice(0, 160) };
}

// ─── The file as written ───

interface Parts {
  wb: string;
  sst: string;
  sheets: string[];
}

/** The sheet parts of the workbook in tab order, from workbook.xml and its relationships. */
async function sheetParts(abs: string): Promise<Array<{ name: string; part: string; state: string }>> {
  const wb = (await zipPart(abs, "xl/workbook.xml")) ?? "";
  const rels = (await zipPart(abs, "xl/_rels/workbook.xml.rels")) ?? "";
  const target = new Map(Array.from(rels.matchAll(/<Relationship\b[^>]*>/g)).map((m) => [/\bId="([^"]*)"/.exec(m[0])?.[1] ?? "", /\bTarget="([^"]*)"/.exec(m[0])?.[1] ?? ""]));
  return Array.from(wb.matchAll(/<sheet\b[^>]*>/g)).map((m) => {
    const id = /\br:id="([^"]*)"/.exec(m[0])?.[1] ?? "";
    const t = (target.get(id) ?? "").replace(/^\/?(xl\/)?/, "");
    return { name: unescapeXml(/\bname="([^"]*)"/.exec(m[0])?.[1] ?? ""), part: `xl/${t}`, state: /\bstate="([^"]*)"/.exec(m[0])?.[1] ?? "visible" };
  });
}

async function readParts(abs: string, parts: string[]): Promise<Parts> {
  const [wb, sst, ...sheets] = await Promise.all([zipPart(abs, "xl/workbook.xml"), zipPart(abs, "xl/sharedStrings.xml"), ...parts.map((p) => zipPart(abs, p))]);
  return { wb: wb ?? "", sst: sst ?? "", sheets: sheets.map((s) => s ?? "") };
}

const sameRaw = (a: Parts, b: Parts) => a.wb === b.wb && a.sst === b.sst && a.sheets.length === b.sheets.length && a.sheets.every((s, i) => s === b.sheets[i]);

const CELL = /<c r="([A-Z]+)(\d+)"([^>]*?)(?:\/>|>(.*?)<\/c>)/gs;

/** The cells of every sheet part (shared strings resolved, formulas by text, shared children as `f:~`) and the rest (merges, names). */
function semantic(p: Parts): { cells: Map<string, string>; other: string } {
  const strings = Array.from(p.sst.matchAll(/<si>(.*?)<\/si>/gs)).map((m) => Array.from(m[1].matchAll(/<t[^>]*>(.*?)<\/t>/gs)).map((t) => t[1]).join(""));
  const cells = new Map<string, string>();
  const other: string[] = [];
  p.sheets.forEach((xml, i) => {
    for (const m of xml.matchAll(CELL)) {
      const body = m[4] ?? "";
      const f = /<f\b([^>]*?)(?:\/>|>(.*?)<\/f>)/s.exec(body);
      const v = /<v>(.*?)<\/v>/s.exec(body)?.[1];
      const inline = /<is>(.*?)<\/is>/s.exec(body)?.[1];
      const t = /\bt="([^"]*)"/.exec(m[3])?.[1] ?? "n";
      if (v === undefined && inline === undefined && !f) continue;
      // An inline string and a shared string with the same text are the same cell (an edit
      // writes shared strings).
      const runs = (x: string) => Array.from(x.matchAll(/<t[^>]*>(.*?)<\/t>/gs)).map((r) => r[1]).join("");
      const val = t === "s" ? strings[Number(v)] : inline !== undefined ? runs(inline) : v;
      cells.set(`${i}!${m[1]}${m[2]}`, f ? `f:${f[2] ?? "~"}` : `${t === "inlineStr" ? "s" : t}:${val}`);
    }
    other.push(`#${i} M:${Array.from(xml.matchAll(/<mergeCell ref="([^"]*)"/g)).map((m) => m[1]).join(",")}`);
  });
  other.push(Array.from(p.wb.matchAll(/<definedName\b[^>]*>.*?<\/definedName>/gs)).map((m) => m[0]).join("\n"));
  return { cells, other: other.join("\n") };
}

/** Same cells (a shared-formula child equals any formula), merges and names. */
function semEqual(a: ReturnType<typeof semantic>, b: ReturnType<typeof semantic>): boolean {
  if (a.other !== b.other || a.cells.size !== b.cells.size) return false;
  for (const [k, x] of a.cells) {
    const y = b.cells.get(k);
    if (y === undefined) return false;
    if (x !== y && !(x.startsWith("f:") && y.startsWith("f:") && (x === "f:~" || y === "f:~"))) return false;
  }
  return true;
}

/** Formula, number and text cells of a sheet part spread over it, plus one empty cell. */
function sampleCells(xml: string, cap: number): Sample[] {
  const hiddenRows = new Set(Array.from(xml.matchAll(/<row\b[^>]*>/g)).filter((m) => /\bhidden="(1|true)"/.test(m[0])).map((m) => Number(/\br="(\d+)"/.exec(m[0])?.[1] ?? 0) - 1));
  const hiddenCols: Array<[number, number]> = Array.from(xml.matchAll(/<col\b[^>]*>/g))
    .filter((m) => /\bhidden="(1|true)"/.test(m[0]))
    .map((m) => [Number(/\bmin="(\d+)"/.exec(m[0])?.[1] ?? 0) - 1, Number(/\bmax="(\d+)"/.exec(m[0])?.[1] ?? 0) - 1]);
  const by: Record<Kind, Sample[]> = { formula: [], number: [], text: [], empty: [] };
  let maxCol = 0;
  let maxRow = 0;
  for (const m of xml.matchAll(CELL)) {
    const body = m[4] ?? "";
    const has = /<f\b/.test(body) || /<v>/.test(body) || /<is>/.test(body);
    if (!has) continue;
    const row = Number(m[2]) - 1;
    const col = colNum(m[1]);
    maxCol = Math.max(maxCol, col);
    maxRow = Math.max(maxRow, row);
    if (hiddenRows.has(row) || hiddenCols.some(([a, b]) => col >= a && col <= b)) continue;
    const t = /\bt="([^"]*)"/.exec(m[3])?.[1] ?? "n";
    const kind: Kind | null = /<f\b/.test(body) ? "formula" : t === "n" ? "number" : t === "s" || t === "str" || t === "inlineStr" ? "text" : null;
    if (kind) by[kind].push({ row, col, kind });
  }
  const spread = (all: Sample[], k: number) => (all.length <= k ? all : Array.from({ length: k }, (_, j) => all[Math.floor(((j + 0.5) * all.length) / k)]));
  const each = Math.max(1, Math.ceil((cap - 1) / 3));
  const picked = [...spread(by.formula, each), ...spread(by.number, each), ...spread(by.text, each)];
  const mid = picked.length ? picked[Math.floor(picked.length / 2)].row : 1;
  const empty: Sample = { row: Math.min(mid + 1, maxRow + 1), col: maxCol + 1, kind: "empty" };
  return [...picked.slice(0, Math.max(1, cap - 1)), empty];
}

// ─── Driving the grid ───

const editor = () => byTestId("canvas-cell-editor", document) as HTMLTextAreaElement | null;
const g2 = () => grid() as unknown as { sheet?: () => string | undefined; scrollTo?: (l: number, t: number) => void; edits?: () => unknown };
/** The editor's undo state (dev hook): stack sizes, saving, read-only, editing. */
const edits = () => g2().edits?.() ?? null;
const saving = () => !!(edits() as { saving?: boolean } | null)?.saving;
const undoDepth = () => (edits() as { undo?: number } | null)?.undo ?? 0;

/** Scrolls the sheet so that (row, col) is on screen, then waits for the paint. */
async function reveal(row: number, col: number) {
  const g = grid();
  for (let i = 0; i < 4; i++) {
    const geo = g.geometry.value;
    if (!geo) throw new Error("grid has no geometry");
    try {
      cellPoint(row, col);
      return;
    } catch {
      /* scrolled out: bring it in */
    }
    const v = g.view.value;
    const to = geo.reveal(row, col, v);
    const far = i > 0 ? 150 : 0;
    g2().scrollTo?.(Math.max(0, to.scrollLeft - (to.scrollLeft !== v.scrollLeft ? far : 0)), Math.max(0, to.scrollTop - (to.scrollTop !== v.scrollTop ? far : 0)));
    await sleep(350);
    await frames(3);
  }
}

/** A row near `row + 2` that is on screen (hidden rows have no box): the target of a fill or paste. */
async function targetRow(row: number, col: number): Promise<number> {
  for (const r of [row + 2, row + 3, row + 4, row + 5]) {
    await reveal(r, col);
    try {
      cellPoint(r, col);
      return r;
    } catch {
      /* hidden or out of view */
    }
  }
  return row + 2;
}

async function selectCell(row: number, col: number) {
  await reveal(row, col);
  await clickCell(row, col);
}

/** Types `text` into the active cell as a person does: a key opens the editor, Enter commits. */
async function typeIn(text: string) {
  const state = JSON.stringify(edits());
  press(text[0], {}, grid().el);
  const ed = await testId("canvas-cell-editor", document, 5000).catch((e: unknown) => {
    throw new Error(`${e instanceof Error ? e.message : String(e)} (editor ${state})`);
  });
  (ed as HTMLTextAreaElement).value = text;
  ed.dispatchEvent(new Event("input", { bubbles: true }));
  await sleep(80);
  press("Enter", {}, ed);
}

/** ⌘V with `text`: the native `paste` event the grid listens to. */
function pasteText(text: string) {
  const g = grid();
  g.el.focus({ preventScroll: true });
  const data = new DataTransfer();
  data.setData("text/plain", text);
  g.el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
}

/** Right-clicks the active cell and runs the host menu's item `id`. */
async function menuOn(row: number, col: number, id: string) {
  const p = cellPoint(row, col);
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 2, buttons: 2 }));
  let item = await menuItem(id);
  if (item.hasAttribute("disabled")) {
    await sleep(2500);
    item = await menuItem(id);
  }
  if (item.hasAttribute("disabled")) throw new Error(`the menu item ${id} is disabled`);
  click(item);
  await frames(2);
}

/**
 * A list validation refusal is the app's alert dialog, not a notice: it is
 * recorded as a warning notice with the dialog's message (as before) so it is classified the same.
 */
function dialogNotice(): boolean {
  const d = shownDialog();
  if (!d) return false;
  const id = d.el.getAttribute("aria-describedby");
  const text = ((id && document.getElementById(id)?.textContent) || d.text).trim();
  if (!seen.some((n) => n.warn && n.text === text)) seen.push({ text, warn: true });
  return true;
}

/** Closes anything left open (dialog, editor, menus) so the next action starts clean. */
async function tidy() {
  const d = shownDialog();
  if (d) {
    // Cancel / No where there is one; a stop alert has OK only (Retry: the editor stays open, Esc below cancels it).
    const b = d.el.querySelector<HTMLElement>('[data-testid="confirm-dialog-cancel"]') ?? d.el.querySelector<HTMLElement>('[data-testid="confirm-dialog-confirm"]');
    if (b) click(b);
    for (let i = 0; i < 40 && shownDialog(); i++) await sleep(50);
    await frames(2);
  }
  if (editor()) press("Escape", {}, editor()!);
  // A refused text waits in the bar under the grid: it is not part of the next action.
  for (let i = 0; i < 20; i++) {
    const discard = byTestId("canvas-kept-discard", document);
    if (!discard) break;
    click(discard);
    await frames(2);
  }
  if (document.querySelector('[role="menu"]')) press("Escape", {}, document.body);
  // The Insert / Delete and Sort… dialogs' Cancel buttons have no testid: each is its dialog's
  // non-primary button (`canvas-structure-btn` / `canvas-sort-btn`).
  const dialog = document.querySelector<HTMLElement>(
    '[data-testid="canvas-structure-dialog"] .canvas-structure-btn:not(.primary), [data-testid="canvas-sort-dialog"] .canvas-sort-btn:not(.primary)',
  );
  if (dialog) click(dialog);
  await frames(2);
}

/** Waits until no warning notice is on screen (a repeated text would not show as new). */
async function quiet() {
  const warn = () => Array.from(document.querySelectorAll('[data-testid="canvas-notice"].warn')).length > 0;
  for (let i = 0; i < 50 && warn(); i++) await sleep(100);
}

interface Ctx {
  abs: string;
  parts: string[];
  orig: Parts;
  origSem: ReturnType<typeof semantic> | null;
  /** Verifier problems the baseline itself has (not blamed on an action). */
  base: string[];
}

/** Whether the file on disk holds the original cells again (bytes may differ: then the cells decide). */
async function restored(c: Ctx): Promise<{ ok: boolean; bytesDiffer: boolean }> {
  const now = await readParts(c.abs, c.parts);
  if (sameRaw(now, c.orig)) return { ok: true, bytesDiffer: false };
  c.origSem ??= semantic(c.orig);
  return { ok: semEqual(semantic(now), c.origSem), bytesDiffer: true };
}

/** The table's own part and range, for every table of the workbook (`xl/tables/tableN.xml`). */
async function tableRanges(abs: string): Promise<string> {
  const out: string[] = [];
  for (let n = 1; ; n++) {
    const xml = await zipPart(abs, `xl/tables/table${n}.xml`);
    if (!xml) return out.join(" ");
    out.push(`${n}:${/<table [^>]*?\bref="([^"]*)"/.exec(xml)?.[1] ?? ""}`);
  }
}

/** Runs `act` and tells what happened; the change is undone with ⌘Z and the file compared. A value
 * typed beside or below a table also grows it, as an undo step of its own (as in Excel, see
 * x-parity-grow): only then a second ⌘Z belongs to the action. */
async function attempt(c: Ctx, action: string, act: () => Promise<void>): Promise<Outcome> {
  await quiet();
  for (let i = 0; i < 10; i++) {
    const v = version();
    await sleep(350);
    if (v === version()) break;
  }
  seen.length = 0;
  shown = (document.querySelector('[data-testid="canvas-notice"]')?.textContent ?? "").trim();
  const prev = version();
  const depth = undoDepth();
  try {
    await act();
  } catch (e) {
    await tidy();
    return { action, result: "error", detail: String(e instanceof Error ? e.message : e).slice(0, 140) };
  }
  const t0 = Date.now();
  // Written, but the sheet does not show the new version yet. Judged now, by a late notice of the
  // undo before it, the action would keep its undo step, and the next ⌘Z would leave the file with it.
  const landing = () => undoDepth() > depth && version() === prev;
  // A write still saving (a long sheet) is not judged yet: it would land after the verdict,
  // unseen and never undone, and the next ⌘Z would undo it instead of its own action.
  while (Date.now() - t0 < 6000 || ((saving() || landing()) && Date.now() - t0 < 60_000)) {
    if (dialogNotice() || seen.some((n) => n.warn)) break;
    if (version() !== prev) {
      await sleep(350);
      break;
    }
    if (Date.now() - t0 > 1500 && seen.length && !editor() && !saving() && !landing()) break;
    await sleep(100);
  }
  const warn = seen.find((n) => n.warn);
  const stuck = !!editor();
  await tidy();
  const changed = version() !== prev;
  let out: Outcome;
  if (warn) out = { action, ...classify(warn) };
  else if (changed || (seen.length && !stuck)) out = { action, result: "done" };
  else out = { action, result: "nothing", detail: stuck ? "the editor stayed open" : seen.length ? `notices: ${seen.map((n) => n.text).join(" | ").slice(0, 100)}` : undefined };
  if (changed) {
    const v = await officeVerify(c.abs);
    const fresh = v.problems.filter((p) => !c.base.includes(p));
    if (fresh.length) out.verifier = fresh.slice(0, 3);
    const before = version();
    const atUndo = JSON.stringify(edits());
    const grown = await tableRanges(c.abs);
    const noticesBefore = seen.length;
    await gridKey("z", { meta: true });
    await waitFor(() => version() !== before, "the undo", 6000).catch(() => null);
    await sleep(200);
    await tidy();
    let r = await restored(c);
    if (!r.ok && action.startsWith("type-") && grown && (await tableRanges(c.abs)) !== grown) {
      const typed = version();
      await gridKey("z", { meta: true });
      await waitFor(() => version() !== typed, "the undo of the typed value", 6000).catch(() => null);
      await sleep(200);
      await tidy();
      r = await restored(c);
      out.detail = "the table grew: two undo steps";
    }
    // The undo of a big sheet may still be writing: look again for up to 20 s before calling it.
    for (let k = 0; k < 20 && !r.ok; k++) {
      await sleep(1000);
      r = await restored(c);
    }
    if (!r.ok) {
      const after = seen.slice(noticesBefore).map((n) => n.text).join(" | ").slice(0, 120);
      out = { ...out, result: "not-restored", reason: out.reason ?? "undo", detail: `${out.result}${out.reason ? ` ${out.reason}` : ""}; at ⌘Z ${atUndo}, now ${JSON.stringify(edits())}, version ${before === version() ? "same" : "moved"}${after ? `, notices: ${after}` : ""}` };
    } else if (r.bytesDiffer) out.bytesDiffer = true;
  }
  return out;
}

const text = async (f: SheetFile, r: number, c: number) => (await displayed(f, r, c, 1, 1)).get(A1(r, c))?.text ?? "";

/** Pastes `t`; an error when nothing of one cell's paste begins within 1.5 s: it waited for its copy. */
async function pasteStarts(t: string) {
  const before = version();
  pasteText(t);
  await waitFor(() => saving() || version() !== before || seen.some((n) => n.warn), "the paste to begin", 1500);
}

/** The actions of one sample cell. */
function actions(f: SheetFile, s: Sample): Array<[string, () => Promise<void>]> {
  const { row, col, kind } = s;
  const filled = kind !== "empty";
  const list: Array<[string, () => Promise<void>]> = [
    ["type-value", async () => {
      await selectCell(row, col);
      await typeIn(kind === "text" ? "Thử nghiệm" : "99");
    }],
    ["type-formula", async () => {
      await selectCell(row, col);
      await typeIn("=ROW()+1");
    }],
  ];
  if (kind === "formula")
    list.push(["edit-formula", async () => {
      await selectCell(row, col);
      grid().el.focus({ preventScroll: true });
      press("F2", {}, grid().el);
      const ed = await testId("canvas-cell-editor", document, 5000);
      (ed as HTMLTextAreaElement).value = `${(ed as HTMLTextAreaElement).value}+1`;
      ed.dispatchEvent(new Event("input", { bubbles: true }));
      await sleep(80);
      press("Enter", {}, ed);
    }]);
  if (filled) {
    list.push(["clear", async () => {
      await selectCell(row, col);
      await gridKey("Delete");
    }]);
    list.push(["fill-down", async () => {
      const tr = await targetRow(row, col);
      await selectCell(row, col);
      await sleep(300);
      const h = await testId("canvas-fill-handle", viewerRoot(), 3000);
      const r = h.getBoundingClientRect();
      const to = cellPoint(tr, col);
      await drag(h, r.left + r.width / 2, r.top + r.height / 2, to.x, to.y);
    }]);
    list.push(["cut-paste", async () => {
      await selectCell(row, col);
      const t = await text(f, row, col);
      await menuOn(row, col, "cut");
      await selectCell(await targetRow(row, col), col);
      await pasteStarts(t);
    }]);
    list.push(["copy-paste", async () => {
      await selectCell(row, col);
      const t = await text(f, row, col);
      await menuOn(row, col, "copy");
      await selectCell(await targetRow(row, col), col);
      await pasteStarts(t);
    }]);
  }
  for (const [name, id] of [["insert-row", "insert-rows-above"], ["delete-row", "delete-rows"], ["insert-col", "insert-cols-left"], ["delete-col", "delete-cols"], ["sort", "sort-asc"], ["filter", "filter-toggle"]] as const)
    list.push([name, async () => {
      await selectCell(row, col);
      await menuOn(row, col, id);
    }]);
  list.push(["format-bold", async () => {
    await selectCell(row, col);
    await pressControl("bold");
  }]);
  if (kind !== "text")
    list.push(["format-number", async () => {
      await selectCell(row, col);
      const now = await engineFormat(f, row, col);
      await pickControl("number", now.numberKind === "percent" ? "number" : "percent");
    }]);
  return list;
}

const show = (o: Outcome) => `${o.action}: ${o.result}${o.reason ? ` [${o.reason}]` : ""}${o.verifier ? ` verifier: ${o.verifier.join("; ")}` : ""}${o.detail && o.result !== "refused-specific" ? ` (${o.detail})` : ""}`;
/** Red: generic, silent, errored, not restored, or a file the verifier rejects. */
const red = (o: Outcome) => o.result === "refused-generic" || o.result === "nothing" || o.result === "error" || o.result === "not-restored" || !!o.verifier;

interface Reason {
  count: number;
  books: Record<string, number>;
  kinds: Record<string, number>;
  actions: Record<string, number>;
  examples: string[];
}

function summarize(rows: Row[], caps: Array<{ book: string; sheet: string; cells: number; swept: number }>) {
  const byResult: Record<string, number> = {};
  const byAction: Record<string, Record<string, number>> = {};
  const reasons: Record<string, Reason> = {};
  let bytesDiffer = 0;
  for (const r of rows) {
    byResult[r.result] = (byResult[r.result] ?? 0) + 1;
    (byAction[r.action] ??= {})[r.result] = (byAction[r.action][r.result] ?? 0) + 1;
    if (r.bytesDiffer) bytesDiffer++;
    if (r.result === "done" && !r.verifier) continue;
    const k = `${r.verifier ? "verifier" : r.result} | ${r.reason ?? "-"}`;
    const e = (reasons[k] ??= { count: 0, books: {}, kinds: {}, actions: {}, examples: [] });
    e.count++;
    e.books[r.book] = (e.books[r.book] ?? 0) + 1;
    e.kinds[r.kind] = (e.kinds[r.kind] ?? 0) + 1;
    e.actions[r.action] = (e.actions[r.action] ?? 0) + 1;
    if (e.examples.length < 3) e.examples.push(`${r.book} ${r.sheet}!${r.cell} ${r.action}${r.detail ? `: ${r.detail}` : ""}`);
  }
  const total = rows.length;
  const top = (o: Record<string, number>) => Object.entries(o).sort((a, b) => b[1] - a[1]).slice(0, 4).map(([k, v]) => `${k}×${v}`).join(", ");
  const table = Object.entries(reasons)
    .sort((a, b) => b[1].count - a[1].count)
    .map(([reason, e]) => ({ reason, count: e.count, actions: top(e.actions), kinds: top(e.kinds), books: top(e.books), examples: e.examples }));
  const redRows = rows.filter(red).map((r) => ({ book: r.book, sheet: r.sheet, cell: r.cell, kind: r.kind, action: r.action, result: r.verifier ? "verifier" : r.result, reason: r.reason, detail: r.detail }));
  return { total, doneRate: total ? Math.round((1000 * (byResult.done ?? 0)) / total) / 10 : 0, byResult, byAction, bytesDiffer, caps, table, red: redRows };
}

const scenario: Scenario = {
  ref: "x-edit-sweep",
  title: "Editing sweep: ordinary edits on a corpus of realistic workbooks",
  async run(h: Harness) {
    h.stepDeadlineMs = 1_800_000;
    const books = BOOKS.filter((b) => !ONLY.length || ONLY.includes(b));
    const rows: Row[] = [];
    const caps: Array<{ book: string; sheet: string; cells: number; swept: number }> = [];
    h.metrics = { cap: CAP, capBook: CAP_BOOK, rows, summary: summarize(rows, caps) };
    const publish = () => ((h.metrics as { summary: unknown }).summary = summarize(rows, caps));
    watchNotices();
    let proj: Awaited<ReturnType<typeof projectWith>> | null = null;
    const first = await h.step("xes-0", "Create the corpus project", "The corpus workbooks are written and pass the Office verifier.", async (s) => {
      proj = await projectWith(h, "Sheet Edit QA", books.map((b) => [`xlsx-edit-${b}`, `desk/${b}.xlsx`] as [string, string]));
      for (const b of books) {
        const v = await officeVerify(proj.abs(`desk/${b}.xlsx`));
        s.check(!v.problems.length, `${b} passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
      }
    });
    if (!first || !proj) return;
    const project = proj as Awaited<ReturnType<typeof projectWith>>;
    for (const b of books) {
      await h.step(`xes-${b}`, b, `Type, formula, clear, fill, cut, copy, insert and delete rows and columns, sort, filter and format on sampled cells of ${b}, ⌘Z after each.`, async (s: StepContext) => {
        const rel = `desk/${b}.xlsx`;
        const abs = project.abs(rel);
        const sheets = (await sheetParts(abs)).filter((x) => x.state === "visible").slice(0, Math.max(2, Math.floor(CAP_BOOK / 3)));
        await openFromTree(rel);
        await testId("canvas-sheet-viewer", document, 20_000);
        await waitFor(() => version(), "the sheet layout", 20_000);
        const parts = (await sheetParts(abs)).map((x) => x.part);
        const orig = await readParts(abs, parts);
        const c: Ctx = { abs, parts, orig, origSem: null, base: [] };
        const perSheet = Math.max(3, Math.min(CAP, Math.floor(CAP_BOOK / sheets.length)));
        let red_ = 0;
        let swept = 0;
        for (const sh of sheets) {
          const tab = Array.from(viewerRoot().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]')).find((t) => t.dataset.sheet === sh.name);
          if (tab && g2().sheet?.() !== sh.name) {
            click(tab);
            await waitFor(() => g2().sheet?.() === sh.name && grid().geometry.value, `the sheet ${sh.name}`, 10_000);
            await sleep(400);
          }
          const xml = orig.sheets[parts.indexOf(sh.part)] ?? "";
          const all = sampleCells(xml, 1000);
          const picks = sampleCells(xml, perSheet);
          caps.push({ book: b, sheet: sh.name, cells: all.length, swept: picks.length });
          s.note(`${b} / ${sh.name}: swept ${picks.length} cells (cap ${perSheet} per sheet, ${CAP_BOOK} per workbook)`);
          const f: SheetFile = { projectId: project.project.id, path: rel, sheet: sh.name };
          for (const p of picks) {
            const outcomes: Outcome[] = [];
            for (const [name, act] of actions(f, p)) {
              const o = await attempt(c, name, act);
              outcomes.push(o);
              if (o.result === "not-restored") {
                // Bring the file back with more undos; if it does not come back, this workbook ends.
                let k = 0;
                for (; k < 4 && !(await restored(c)).ok; k++) {
                  await gridKey("z", { meta: true });
                  await sleep(900);
                }
                o.detail = `${o.detail ?? ""}; restored after ${k} more ⌘Z`;
                if (!(await restored(c)).ok) {
                  outcomes.push({ action: "restore", result: "error", detail: "the file did not come back to its original cells (baseline taken again)" });
                  c.orig = await readParts(abs, parts);
                  c.origSem = null;
                  c.base = (await officeVerify(abs)).problems;
                  break;
                }
              }
            }
            const cell = A1(p.row, p.col);
            for (const o of outcomes) rows.push({ ...o, book: b, sheet: sh.name, cell, kind: p.kind });
            swept++;
            const bad = outcomes.filter(red);
            const known = outcomes.filter((o) => !red(o) && o.result !== "done");
            if (bad.length) red_++;
            const label = `${sh.name}!${cell} [${p.kind}]`;
            s.check(!bad.length, bad.length ? `${label} ${bad.map(show).join(" · ")}` : `${label} ok${known.length ? ` (refused: ${known.map(show).join(" · ")})` : ""}`);
          }
        }
        const v = await officeVerify(abs);
        s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
        s.note(`${b}: ${red_} of ${swept} cells red`);
        publish();
        await s.shot();
      });
    }
    publish();
  },
};

export default scenario;
