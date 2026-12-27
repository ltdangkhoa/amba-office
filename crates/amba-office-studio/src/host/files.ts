/** The open files and the notice line. */
import { askConfirm } from "amba-office-vue";
import { computed, reactive, ref } from "vue";
import { errorText, isStudioError, startLanguage, startNumbers, t, type TextKey } from "../i18n";
import { commands, listenForSheets, onStudio, type OpenedFiles, type StudioFile } from "./commands";

/** A cell, from 0, on a sheet by its name. */
export interface CellPlace {
  sheet: string;
  row: number;
  col: number;
}

export interface OpenFile extends StudioFile {
  /**
   * Changes when another program changed the file. The grid then reads it again and the editor
   * drops its undo steps, so an own write must not change it.
   */
  outside: string | undefined;
  /** Where its first view starts, for a copy that goes on where its original was. */
  startAt?: CellPlace;
  /** The file is not on the disk now. */
  gone: boolean;
  /** A change has been on its way to the file for a moment. */
  saving: boolean;
  /** A text that could not be saved is still in its cell; of a document: that, or its last write failed. */
  unsaved: boolean;
  /** The last write was refused because another program has the file open (`elsewhere`). */
  openElsewhere?: boolean;
  /** Its pane shows no content, but why it cannot be read, or asks for the password. */
  unread: boolean;
  /** It was opened with a password, and saving keeps it. */
  password: boolean;
}

export interface Notice {
  text: string;
  warn: boolean;
  /** What else there is to know about it. */
  tip?: string;
}

export const files = reactive<OpenFile[]>([]);
export const activeId = ref<string | null>(null);
export const activeFile = computed(() => files.find((f) => f.id === activeId.value) ?? null);
export const notice = ref<Notice | null>(null);
/** The app is listened to: from now on no change of an open file is missed. */
export const started = ref(false);

export function say(key: TextKey, params?: Record<string, string>, warn = false, tip?: TextKey) {
  notice.value = { text: t(key, params), warn, tip: tip && t(tip) };
}

export function sayError(e: unknown) {
  notice.value = { text: errorText(e), warn: true };
}

/** Asks whether the file has a password now. */
export function markPassword(file: OpenFile) {
  void commands.hasPassword(file.id).then(
    (has) => (file.password = has === true),
    () => {},
  );
}

function show(file: StudioFile, startAt?: CellPlace) {
  const known = files.find((f) => f.id === file.id);
  if (known) Object.assign(known, file);
  else files.push({ ...file, startAt, outside: undefined, gone: false, saving: false, unsaved: false, unread: false, password: false });
  activeId.value = file.id;
  markPassword(files.find((f) => f.id === file.id)!);
}

function showAll(opened: OpenedFiles) {
  notice.value = null;
  opened.files.forEach((f) => show(f));
  if (opened.failed.length) {
    const reasons = opened.failed.map((f) => `${f.name}: ${errorText(f.error)}`);
    notice.value = { text: reasons.join("\n"), warn: true };
  }
}

export async function openFiles() {
  try {
    showAll(await commands.openDialog());
  } catch (e) {
    sayError(e);
  }
}

/** The window closes. `since`: when it was asked to, or the last write ended (`performance.now()`). */
export interface Closing {
  since: number;
}
/** A change could not be saved, and its editor has let `text` go. */
export interface Dropped {
  text: string;
}
/** The text of a comment that is not sent, or a text not saved in the box of the cell `place`. */
export type Waiting = string | { value: string; place: string } | null;
/** `copy`: only a copy is made, so a text the file refused may go on waiting in the editor. */
export type Finish = (closing?: Closing, copy?: boolean) => Promise<boolean | Dropped>;

/**
 * Each open file's way to save what is typed and wait for its writes; not true when one failed.
 * `waits`: a text that only the person sends or saves: a comment of a document, or what is typed in
 * the box of a cell. A copy goes without it, but closing would lose it.
 */
const finishers = new Map<string, { finish: Finish; waits: () => Waiting }>();

/** Asked before a file, or the window, closes. Returns what takes `finish` back. */
export function onFinish(id: string, finish: Finish, waits: () => Waiting = () => null): () => void {
  finishers.set(id, { finish, waits });
  return () => void finishers.delete(id);
}

/** Whether everything typed into the file is in it now. If not, the file is shown with the reason. */
async function finished(id: string, closing?: Closing, copy = false): Promise<boolean> {
  const done = await (finishers.get(id)?.finish(closing, copy) ?? true);
  if (done === true) return true;
  activeId.value = id;
  const name = files.find((f) => f.id === id)?.name ?? "";
  say("stays_open", { name }, true);
  // Nothing else has the text any more.
  if (done && notice.value) notice.value.text += `\n${t("text_dropped", { value: done.text, place: name })}`;
  return false;
}

/** Whether the file can close without a loss. If not, it is shown with the reason. */
async function mayClose(id: string, closing?: Closing): Promise<boolean> {
  if (!(await finished(id, closing))) return false;
  const waiting = finishers.get(id)?.waits();
  if (!waiting) return true;
  activeId.value = id;
  const name = files.find((f) => f.id === id)?.name ?? "";
  if (typeof waiting === "string") say("comment_waits", { name, value: waiting }, true);
  else say("box_waits", { name, ...waiting }, true);
  return false;
}

/** Whether everything typed is saved, so the window may close. */
async function allFinished(): Promise<boolean> {
  const closing = { since: performance.now() };
  try {
    for (const { id } of [...files]) if (!(await mayClose(id, closing))) return false;
    return true;
  } catch (e) {
    sayError(e);
    return false;
  }
}

export async function saveCopy(id: string) {
  try {
    if (!(await finished(id))) return;
    const copy = await commands.saveCopy(id);
    if (!copy) return;
    show(copy);
    say("copy_saved", { name: copy.name });
  } catch (e) {
    sayError(e);
  }
}

/** The files a copy is being made of: a second click asks for no second dialog. */
const copying = new Set<string>();

/** Saves an older file as `.xlsx`. The copy opens at the cell `at`. */
export async function copyAsXlsx(id: string, at?: CellPlace) {
  if (copying.has(id)) return;
  copying.add(id);
  try {
    if (!(await finished(id, undefined, true))) return;
    const done = await commands.copyAsXlsx(id, false).catch(async (e: unknown) => {
      if (!isStudioError(e) || e.code !== "crypto_copy_unprotected") throw e;
      const answer = await askConfirm({
        kind: "confirm",
        title: t("copy_unprotected_title"),
        message: t("copy_unprotected_message"),
        confirmLabel: t("copy_unprotected_confirm"),
        cancelLabel: t("cancel"),
        start: "cancel",
      });
      return answer === "confirm" ? commands.copyAsXlsx(id, true) : null;
    });
    if (!done) return;
    show(done.file, at);
    say(done.macrosDropped ? "copy_without_macros" : "copy_saved", { name: done.file.name }, done.macrosDropped);
  } catch (e) {
    sayError(e);
  } finally {
    copying.delete(id);
  }
}

export async function closeFile(id: string) {
  if (!(await mayClose(id))) return;
  const at = files.findIndex((f) => f.id === id);
  if (at < 0) return;
  files.splice(at, 1);
  notice.value = null;
  if (activeId.value === id) activeId.value = (files[at] ?? files[at - 1])?.id ?? null;
  await commands.close(id).catch(sayError);
}

/** Listens to the app, then opens the files named on the command line. */
export async function start() {
  try {
    await listenForSheets();
    await onStudio("amba-office://file-changed", ({ id, fileVersion }) => {
      const file = files.find((f) => f.id === id);
      if (!file) return;
      file.outside = fileVersion;
      file.gone = false;
      markPassword(file);
      say("file_changed", { name: file.name });
    });
    await onStudio("amba-office://file-gone", ({ id }) => {
      const file = files.find((f) => f.id === id);
      if (!file) return;
      file.gone = true;
      say("file_gone", { name: file.name }, true);
    });
    await onStudio("studio-closing", async () => commands.closeReady(await allFinished()));
    const { opened, language, numbers } = await commands.startup();
    startLanguage(language);
    startNumbers(numbers);
    showAll(opened);
  } catch (e) {
    sayError(e);
  } finally {
    started.value = true;
  }
}
