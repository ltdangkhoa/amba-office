/**
 * Which editors of the page show which file, by its id. It hands them the news of their file, tells the others when one
 * of them has written it, and frees the file with its last editor. The editors share nothing else.
 */
import { commands, listenForSheets, onOffice } from "./commands";
import type { Closing, OfficeFile } from "./openFile";

/** One editor, as the page knows it. */
export interface Shown {
  /** Somebody else wrote the file. `byProgram`: not another editor of this page. */
  changed(version: string, byProgram: boolean): void;
  gone(): void;
  /** Whether it can close without a loss. If not, it has said why. */
  canClose(closing?: Closing): Promise<boolean>;
}

const shown = new Map<string, Set<Shown>>();
/** The files that were freed: the plugin gives a new id to a file that is opened again. */
const freed = new Map<string, Promise<void>>();

let listening: Promise<void> | null = null;

/** Hears of the open files. Once it has resolved, no change is missed. */
export function listenToFiles(): Promise<void> {
  return (listening ??= (async () => {
    await listenForSheets();
    await onOffice("amba-office://file-changed", ({ id, fileVersion }) => shown.get(id)?.forEach((e) => e.changed(fileVersion, true)));
    await onOffice("amba-office://file-gone", ({ id }) => shown.get(id)?.forEach((e) => e.gone()));
  })().catch((e: unknown) => {
    listening = null;
    throw e;
  }));
}

async function close(id: string) {
  try {
    await commands.close(id);
  } catch (e) {
    // Nothing of the person's is lost: every write has ended, and no lock is held between two writes. The file stays open
    // in the plugin until the app ends; opened again it works as before, one with a password without asking for it.
    console.warn("A file could not be closed:", e);
  }
}

async function free(id: string) {
  // Another editor may take the file over in the same update of the page, or with an answer that is just coming in.
  await new Promise((done) => setTimeout(done));
  if (shown.has(id)) return;
  const closed = close(id);
  freed.set(id, closed);
  await closed;
}

/** The editor `e` shows the file `id`. Returns what ends that. */
export function show(id: string, e: Shown): () => Promise<void> {
  const all = shown.get(id) ?? new Set();
  shown.set(id, all.add(e));
  return async () => {
    if (!all.delete(e) || all.size) return;
    shown.delete(id);
    await free(id);
  };
}

/** `by` has written the file: its other editors read it again. */
export function wrote(id: string, version: string, by?: Shown) {
  for (const e of shown.get(id) ?? []) if (e !== by) e.changed(version, false);
}

/** Opens the file at `path`, and once more when it was just being freed. */
export async function openPath(path: string): Promise<OfficeFile> {
  const file = await commands.openPath(path);
  const closed = freed.get(file.id);
  if (!closed) return file;
  await closed;
  return commands.openPath(path);
}

/**
 * Whether every editor of the page can close without a loss. What is typed is saved first. The first one that cannot says
 * why, and the others are not asked.
 */
export async function canCloseAll(): Promise<boolean> {
  const closing = { since: performance.now() };
  for (const e of [...shown.values()].flatMap((all) => [...all])) if (!(await e.canClose(closing))) return false;
  return true;
}
