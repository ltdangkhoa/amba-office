/** The tests' way to use the studio: through its buttons and tabs, and its own commands. */
import { invoke } from "@tauri-apps/api/core";
import { click, frames, waitFor } from "amba-office-qa/dom";
import { grid } from "amba-office-qa/grid";
import type { Harness } from "amba-office-qa/harness";
import type { QaDocument, QaFile, QaFixture, QaHost, QaLayout, QaPlace } from "amba-office-qa/host";
import type { Scenario } from "amba-office-qa/scenario";
import { wordView } from "amba-office-qa/word";
import type { NewFileFormat } from "amba-office-vue/tauri";
import { defaultMessages, type OfficeMessageKey } from "amba-office-vue";
import { sheetMessages, sheetText, type SheetTextKey } from "amba-office-vue/sheet";
import { slideMessages, slideText, type SlideTextKey } from "amba-office-vue/slides";
import { wordMessages, wordText, type WordTextKey } from "amba-office-vue/word";
import { commands, deckCommands, loadedTexts, loadTexts, office, onSheetComplete, wordsOf, wroteElsewhere, type EditorTextKey, type OfficeError } from "amba-office-vue/tauri/internal";
import { heldForTests } from "../src/host/devHook";
import { activeFile, files, started } from "../src/host/files";
import { numbersOf } from "amba-office-render";
import { computed } from "vue";
import { catalogues, chooseLanguage, language, LANGUAGES, startNumbers, type Language, type TextKey } from "../src/i18n";
import { DIFFERENCES, WITHOUT_CONVERTER, WITHOUT_PDF_READER } from "./differences";
import { hasPdfReader, pdfInfo } from "./pdf";

/** The folder of the scenario's files. */
let root = "";
/** The `rel` of a file by the name its tab shows, `folder/file`. Fixtures sit in one folder. */
const rels = new Map<string, string>();
/** The `rel` of files that only a test has open, by id. */
const quiet = new Map<string, string>();

const absolute = (rel: string) => `${root}/${rel}`;
const shownAs = (rel: string) => absolute(rel).split("/").slice(-2).join("/");
const shownName = (f: { folder: string; name: string }) => `${f.folder}/${f.name}`;
const openFile = (rel: string) => files.find((f) => shownName(f) === shownAs(rel));

/** The tab of the open file `rel`. */
export const tabOf = (rel: string) =>
  [...document.querySelectorAll<HTMLElement>("[data-testid='studio-file-tab']")].find((tab) => tab.querySelector<HTMLElement>(".file-name")?.title === shownAs(rel)) ?? null;
export const paneOf = (rel: string) => document.querySelector<HTMLElement>(`[data-testid='studio-pane'][data-id="${openFile(rel)?.id ?? ""}"]`);

/** A button of the window that can be clicked now. */
export const button = (id: string) => waitFor(() => document.querySelector<HTMLButtonElement>(`[data-testid='${id}']:not(:disabled)`), `the button ${id}`, 30_000);

/** The same in the file in front: each open file has a pane with its own. */
const inFront = (id: string) => document.querySelector<HTMLElement>(`[data-testid='studio-pane']:not(.away) [data-testid='${id}']`);
async function pressInFront(id: string) {
  click(await waitFor(() => (inFront(id)?.matches(":not(:disabled)") ? inFront(id) : null), `the button ${id}`, 30_000));
}

/** Polls once a frame: `waitFor` would add its pause to the times that are measured. */
async function soon(ok: () => boolean, what: string, timeout: number) {
  const end = performance.now() + timeout;
  while (!ok()) {
    if (performance.now() > end) throw new Error(`timed out waiting for ${what}`);
    await frames(1);
  }
}

/** Clicks a button that shows a dialog, and answers it: `chosen`, or `null` for Cancel. */
export async function answer(id: "studio-open" | "studio-save-copy" | `studio-new-${NewFileFormat}` | `studio-empty-new-${NewFileFormat}`, chosen: string[] | null) {
  const asks = await button(id);
  await willChoose(chosen);
  click(asks);
}

/** Answers the next dialog. */
export async function willChoose(chosen: string[] | null) {
  await invoke("qa_dialog_answer", { paths: chosen?.map(absolute) ?? null });
  chosen?.forEach((rel) => rels.set(shownAs(rel), rel));
}

/** The sheet is laid out and has a size, so a click lands on a cell. */
function laidOut(): boolean {
  try {
    return !!grid().geometry.value && grid().view.value.width > 0;
  } catch {
    return false; // No grid yet.
  }
}

/** The document in front has its first page. */
function pagesShown(): boolean {
  try {
    const view = wordView();
    return !!inFront("word-pages-viewer")?.parentElement?.contains(view.el) && !!view.layout.value && view.lists.value.has(0);
  } catch {
    return false; // No page view yet.
  }
}

/** The deck in front has its slides. */
const slidesShown = () => Number(inFront("slides-thumbs")?.dataset.slideCount ?? 0) > 0 && !!inFront("slides-main");

/** The editor of the file in front can be used. */
function editorShown(): boolean {
  const format = activeFile.value?.format;
  return format === "docx" || format === "doc" ? pagesShown() : format === "pptx" || format === "ppt" ? slidesShown() : laidOut();
}

/** The file in front shows why it has no sheet, or asks for its password. */
const noSheet = () => document.querySelector<HTMLElement>("[data-testid='studio-pane']:not(.away) .pane-state");

/** A speed test is recording. It watches for the paint itself, and a wait here would move its numbers. */
const recording = () => !!(window as unknown as { __ambaGridPerf?: { frame?: unknown } | null }).__ambaGridPerf?.frame;

async function bringForward(rel: string) {
  const tab = tabOf(rel);
  if (tab && !tab.classList.contains("active")) click(tab.querySelector(".file-name")!);
  await soon(() => !!tabOf(rel)?.classList.contains("active"), `${rel} in front`, 30_000);
}

/** The id of `rel`. A file that is not open counts as open from now on, for the commands only. */
export async function idOf(rel: string): Promise<string> {
  const shown = openFile(rel);
  if (shown) return shown.id;
  const id = await invoke<string>("qa_target", { path: absolute(rel) });
  quiet.set(id, rel);
  return id;
}

function relOf(id: string): string {
  const f = files.find((file) => file.id === id);
  return (f && rels.get(`${f.folder}/${f.name}`)) ?? quiet.get(id) ?? "";
}

async function closeFile(rel: string, timeout = 120_000) {
  await bringForward(rel);
  const pane = paneOf(rel);
  click(tabOf(rel)!.querySelector("[data-testid='studio-file-close']")!);
  await waitFor(() => !tabOf(rel) && !pane?.isConnected, `${rel} to close`, timeout);
  await frames(2);
}

/** A write past the page's editor: the page is told as it is about another program's change. */
export async function past<T extends { fileVersion: string }>(f: QaDocument, write: (id: string) => Promise<T>): Promise<T> {
  const id = await idOf(f.path);
  const done = await write(id);
  wroteElsewhere(id, done.fileVersion);
  return done;
}
const resize = (f: QaFile, sizes: Parameters<typeof commands.resize>[2], base: string) => past(f, (id) => commands.resize(id, f.sheet, sizes, base));

/** A text of the window or of an editor in every language. */
export const wordings = (key: TextKey | EditorTextKey) =>
  LANGUAGES.map(({ code }) => (key in catalogues[code] ? catalogues[code][key as TextKey] : wordsOf(computed(() => loadedTexts(code))).t(key as EditorTextKey)));

/** What the studio skips in this run: more when no converter is given. The harness reads it as it is after `appReady`. */
const differences: Record<string, string> = { ...DIFFERENCES };

export const studioHost: QaHost = {
  differences,
  async appReady() {
    await waitFor(() => started.value, "the studio to start", 30_000);
    await Promise.all(LANGUAGES.map(({ code }) => loadTexts(code)));
    // The region of the computer that runs this would change every number.
    startNumbers(numbersOf(language.value));
    if (!(await invoke<boolean>("qa_has_converter"))) Object.assign(differences, WITHOUT_CONVERTER);
    if (!hasPdfReader()) Object.assign(differences, WITHOUT_PDF_READER);
  },
  async projectWith(h: Harness, name: string, fixtures: QaFixture[]): Promise<QaPlace> {
    root = `${h.config.workDir}/${name}`;
    for (const [kind, rel] of fixtures) await invoke("qa_fixture", { kind, path: absolute(rel) });
    return { project: { id: "" }, dir: root, abs: absolute };
  },
  async openFile(rel) {
    // The studio shows no pictures: a person who leaves a document for one closes it.
    if (/\.png$/.test(rel)) return void (activeFile.value && (await closeFile(rels.get(shownName(activeFile.value))!)));
    if (tabOf(rel)) return bringForward(rel);
    await answer("studio-open", [rel]);
    await soon(() => !!tabOf(rel)?.classList.contains("active"), `${rel} to open`, 30_000);
    if (!recording()) await soon(() => !!noSheet() || editorShown(), `the content of ${rel}`, 30_000);
  },
  closeFile,
  async closeAll(timeout) {
    const closed: string[] = [];
    while (files.length) {
      const front = document.querySelector<HTMLElement>("[data-testid='studio-file-tab'].active .file-name");
      const rel = rels.get(front?.title ?? "");
      if (!rel) throw new Error("a file is open that no test opened");
      await closeFile(rel, timeout);
      closed.push(rel);
    }
    return closed;
  },
  tile: async (f, area, locale) => commands.tile(await idOf(f.path), f.sheet, area, locale),
  layout: async (f) => (await commands.layout(await idOf(f.path), f.sheet)) as unknown as QaLayout,
  async find(f, query, locale, page) {
    const id = await idOf(f.path);
    if (!page) return office("find", { id, sheet: f.sheet, query, locale, page: {} });
    return commands.find(id, f.sheet, query, locale, { from: page.from ?? null, limit: page.limit, searchId: page.searchId }).catch((e: OfficeError) => {
      throw e.code === "cancelled" ? e.code : e;
    });
  },
  cancelFind: (searchId, release) => commands.findCancel(searchId, release),
  replaceFind: async (f, query, options, locale) => commands.replaceFind(await idOf(f.path), f.sheet, query, options, locale),
  replaceAll: async (f, query, replacement, options, base, locale) => commands.replace(await idOf(f.path), f.sheet, { find: query, with: replacement, options, cell: null }, base, locale),
  charts: async (f, locale) => (await commands.charts(await idOf(f.path), f.sheet, locale)) as unknown as Awaited<ReturnType<QaHost["charts"]>>,
  cellFormat: (f, row, col, locale) => invoke("qa_cell_format", { path: absolute(f.path), sheet: f.sheet, row, col, locale }),
  formatCells: async (f, areas, action, base) => commands.format(await idOf(f.path), f.sheet, areas, action, base),
  resizeRows: (f, rows, base) => resize(f, { cols: [], rows }, base),
  resizeCols: (f, cols, base) => resize(f, { cols, rows: [] }, base),
  notes: async (f) => commands.notes(await idOf(f.path), f.sheet),
  async writeThread(f, at, author, texts) {
    await past(f, async (id) => {
      let fileVersion = (await commands.layout(id, f.sheet)).fileVersion!;
      for (const [i, text] of texts.entries()) ({ fileVersion } = await commands.editNote(id, f.sheet, at, { kind: i ? "reply" : "setComment", text }, author, fileVersion));
      return { fileVersion };
    });
  },
  pivots: async (f) => commands.pivots(await idOf(f.path)),
  pivotPanel: async (f, name) => commands.pivotFields(await idOf(f.path), f.sheet, name),
  refreshPivot: (f, name, base) => past(f, (id) => commands.refreshPivot(id, f.sheet, name, base)),
  refreshAllPivots: (timeout) => waitFor(() => document.querySelector<HTMLElement>("[data-testid='studio-pane']:not(.away) [data-testid='studio-refresh-pivots']:not(:disabled)"), "the button that refreshes the pivots", timeout).catch(() => null),
  slideLayout: async (f, locale) => deckCommands.layout(await idOf(f.path), locale === undefined ? undefined : { language: locale, numbers: numbersOf(locale) }),
  chartData: async (f, slide, shapeId) => deckCommands.chart(await idOf(f.path), slide, shapeId),
  slideFormat: async (f, slide, shapeId, para, from, to) => deckCommands.format(await idOf(f.path), { slide, shapeId, cell: null, para }, from, to),
  /** Refused by the Rust side as another program's lock is, and read-only on the page. */
  async hold(f, busy) {
    const id = await idOf(f.path);
    await invoke("qa_hold", { path: absolute(f.path), busy });
    if (busy) heldForTests.add(id);
    else heldForTests.delete(id);
  },
  checkNumbers: async () => click(await button("studio-check-numbers")),
  onSheetComplete: async (cb) => onSheetComplete((e) => cb({ filePath: relOf(e.id), fileVersion: e.fileVersion, layout: e.layout as unknown as QaLayout | null, error: e.error })),
  willSave: (rel) => willChoose([rel]),
  async pickPicture(rel, press) {
    await willChoose([rel]);
    await press();
  },
  startPdfExport: () => pressInFront("studio-export-pdf"),
  async exportPdfBytes(f, locale) {
    return { bytes: new Uint8Array(await invoke<ArrayBuffer>("qa_pdf_bytes", { id: await idOf(f.path), locale })), path: null };
  },
  startTidy: () => pressInFront("studio-tidy"),
  tidyOffered: (timeout) => waitFor(() => inFront("studio-tidy"), "the button that cleans the file", timeout).then(() => true, () => false),
  fileNotice(kind) {
    const line = document.querySelector<HTMLElement>("[data-testid='studio-notice']");
    const says = (key: EditorTextKey) => wordings(key).some((text) => text.split("{name}").every((part) => line?.textContent?.includes(part)));
    if (!says(kind === "macros" ? "copy_without_macros" : "file_repaired")) return null;
    return kind === "repairedTip" ? line!.querySelector<HTMLElement>("[data-testid='studio-notice-tip']") : line;
  },
  openError: noSheet,
  tooOldNotice() {
    const line = [...document.querySelectorAll<HTMLElement>(".pane-state")].find((el) => el.offsetParent && wordings("error_ppt_pp95").includes(el.textContent!.trim()));
    return line ? { why: line, tip: line } : null;
  },
  async pdfSaved(rel, timeout) {
    const name = rel.split("/").pop()!;
    const line = () => document.querySelector<HTMLElement>("[data-testid='studio-notice']")?.textContent?.trim() ?? "";
    const says = (key: EditorTextKey) => wordings(key).some((w) => w.split("{name}").every((part) => line().includes(part.split("{scripts}")[0])));
    const said = await waitFor(() => (says("pdf_saved") || says("pdf_missing_fonts")) && line().includes(name) && line(), `the notice of ${name}`, timeout);
    if (says("pdf_missing_fonts")) throw new Error(said);
    return said;
  },
  pdfInfo,
  zoomInBar: true,
  setLanguage(code) {
    const before = language.value;
    chooseLanguage(code as Language);
    startNumbers(numbersOf(code));
    return before;
  },
  texts(key) {
    // The notice of the app names the file first.
    if (key === "bin_save_repaired") return wordings("file_repaired").map((text) => text.replace("{name}", "").trim());
    return LANGUAGES.flatMap(({ code }) => {
      const own = loadedTexts(code);
      const said: string[] = [];
      if (key in sheetMessages) said.push(sheetText(key as SheetTextKey, undefined, own.sheet));
      if (key in wordMessages) said.push(wordText(key as WordTextKey, undefined, own.word));
      if (key in slideMessages) said.push(slideText(key as SlideTextKey, undefined, own.slides));
      if (key in defaultMessages.en) said.push(own.parts?.[key as OfficeMessageKey] ?? defaultMessages.en[key as OfficeMessageKey]!);
      return said;
    });
  },
};

/** A scenario whose files have Vietnamese numbers, with the studio in that language while it runs. */
export const inVietnamese = (scenario: Scenario): Scenario => ({
  ...scenario,
  async run(h) {
    const before = studioHost.setLanguage("vi");
    try {
      await scenario.run(h);
    } finally {
      studioHost.setLanguage(before);
    }
  },
});
