/** The open files and the notice line. Each file has an `OfficeEditor`, which saves it and says how it is. */
import { listen } from "@tauri-apps/api/event";
import { canCloseAll, newFile as makeFile, officeErrorText, openFiles as chooseFiles, type CellPlace, type NewFileFormat, type OfficeApp, type OfficeFile, type OfficeNotice, type OfficeState, type OfficeStateDetails, type OfficeView, type OfficeViewer, type OpenedFiles } from "amba-office-vue/tauri";
import type { OfficeDebug } from "amba-office-vue/tauri/internal";
import { computed, nextTick, reactive, ref, shallowRef } from "vue";
import { language, startLanguage, startNumbers, t } from "../i18n";
import { closeReady, startup } from "./window";

export interface OpenFile extends OfficeFile {
  /** Where its first view starts, for a copy that goes on where its original was. */
  startAt?: CellPlace;
  /** What its editor says of it. */
  state: OfficeState;
  details: OfficeStateDetails;
}

/** What the window asks of an editor. */
interface Editor {
  canClose(): Promise<boolean>;
  saveCopy(): Promise<string | null>;
  readonly view: OfficeView | null;
}

export const files = reactive<OpenFile[]>([]);
export const activeId = ref<string | null>(null);
export const activeFile = computed(() => files.find((f) => f.id === activeId.value) ?? null);
export const notice = ref<OfficeNotice | null>(null);
/** The app is listened to: from now on no change of an open file is missed. */
export const started = ref(false);
/** What the tests in the running app look into; in dev builds only. */
export const debug = shallowRef<OfficeDebug>();

/** The files, by id, that a test shows without the bars of the editor. */
export const viewers = reactive(new Map<string, OfficeViewer>());

const editors = new Map<string, Editor>();
/** The handle a test drives such a file with. */
export const viewOf = (id: string) => editors.get(id)?.view ?? null;
/** The editor of the file `id` is on the page, or gone. */
export function setEditor(id: string, editor: Editor | null) {
  if (editor) editors.set(id, editor);
  else editors.delete(id);
}

export async function sayError(e: unknown) {
  notice.value = { text: await officeErrorText(e, language.value), warn: true };
}

function show(file: OfficeFile, startAt?: CellPlace) {
  const known = files.find((f) => f.id === file.id);
  if (known) Object.assign(known, file);
  else files.push({ ...file, startAt, state: "opening", details: { file: null, text: "", warn: false, unread: true, password: false } });
  activeId.value = file.id;
}

/** What the window does for its editors: one line for all notices, and a tab for each copy. */
export const app: OfficeApp = {
  notice: (n) => (notice.value = n),
  openCopy: show,
};

async function showAll(opened: OpenedFiles) {
  notice.value = null;
  opened.files.forEach((f) => show(f));
  if (opened.failed.length) {
    const reasons = await Promise.all(opened.failed.map(async (f) => `${f.name}: ${await officeErrorText(f.error, language.value)}`));
    notice.value = { text: reasons.join("\n"), warn: true };
  }
}

export async function openFiles() {
  try {
    await showAll(await chooseFiles());
  } catch (e) {
    await sayError(e);
  }
}

export async function newFile(format: NewFileFormat) {
  try {
    const made = await makeFile(format, t(`new_${format}_name`));
    if (!made) return;
    notice.value = null;
    show(made);
  } catch (e) {
    await sayError(e);
  }
}

export async function saveCopy(id: string) {
  await editors.get(id)?.saveCopy();
}

export async function closeFile(id: string) {
  if (!((await editors.get(id)?.canClose()) ?? true)) return;
  const at = files.findIndex((f) => f.id === id);
  if (at < 0) return;
  files.splice(at, 1);
  notice.value = null;
  if (activeId.value === id) activeId.value = (files[at] ?? files[at - 1])?.id ?? null;
  await nextTick();
}

/** Opens the files named on the command line. The Rust side asks before the window closes. */
export async function start() {
  try {
    if (import.meta.env.DEV) debug.value = (await import("./devHook")).debug;
    await listen("studio-closing", async () => closeReady(await canCloseAll()));
    const { opened, language: system, numbers } = await startup();
    startLanguage(system);
    startNumbers(numbers);
    await showAll(opened);
  } catch (e) {
    await sayError(e);
  } finally {
    started.value = true;
  }
}
