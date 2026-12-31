/**
 * What the parts of one editor share about their file: its state, its words, its notices, and how it is saved, copied
 * and closed. Each `OfficeEditor` has one of its own.
 */
import type { NumberLocale, OfficeLocale } from "amba-office-render";
import { reactive, type AppContext, type Ref } from "vue";
import type { OfficeViewer } from "../document/viewer";
import type { SheetQuestions } from "../sheet/sheetQuestions";
import type { ToolbarSetup } from "../tool-tabs";
import { commands } from "./commands";
import type { OfficeDebug } from "./debug";
import type { EditorTextKey } from "./editorMessages";
import type { CellPlace, Closing, Dropped, Finish, OfficeFile, OfficeNotice, OpenFile, Waiting } from "./openFile";
import { show, wrote, type Shown } from "./shownFiles";
import { isOfficeError, type TextParams, type Words } from "./words";

/** What an app does itself in place of the editor. Each part may be left out. */
export interface OfficeApp {
  /** Shows a sentence about the file. Without it the editor has a line of its own. */
  notice?(notice: OfficeNotice): void;
  /** Asks the person; without it the dialogs of this package do. */
  questions?: SheetQuestions;
  /** Opens a web or mail address of the file; without it the system does. */
  openLink?(address: string): Promise<void> | void;
  /** Takes a copy that was saved and shows it, at the cell `at` when it is known. Without it the copy is only saved. */
  openCopy?(file: OfficeFile, at?: CellPlace): void;
}

/** What an app changes in the toolbars, by the kind of file. The ids of the commands are in the guide of each editor. */
export interface OfficeToolbar {
  sheet?: ToolbarSetup;
  word?: ToolbarSetup;
  slides?: ToolbarSetup;
}

export interface OfficeOptions {
  /** The Vue app that own dialogs belong to. */
  context?: AppContext;
  file: OfficeFile;
  startAt?: CellPlace;
  words: Words;
  /** The language with the person's signs. */
  locale: Readonly<Ref<OfficeLocale & { language: string; numbers: NumberLocale }>>;
  dark: Readonly<Ref<boolean>>;
  /** The name that new notes and comments are signed with. */
  author: () => string | undefined;
  app: () => OfficeApp;
  toolbar?: () => OfficeToolbar;
  /** What the names of the kept choices, such as the zoom, start with. */
  settings: string;
  debug?: OfficeDebug;
  /** The file is only shown, without bars (`viewer` of the editors' ports). */
  viewer?: () => OfficeViewer | undefined;
  /** Shows a notice in the editor. */
  notice(notice: OfficeNotice): void;
  /** Something failed. `text`: in the person's words. */
  failed(text: string, code?: string): void;
  /** The person has to look at this editor. */
  attention(): void;
}

export interface Office extends Words, Pick<OfficeOptions, "locale" | "dark" | "settings" | "debug" | "viewer"> {
  file: OpenFile;
  signature(): string;
  say(key: EditorTextKey, params?: TextParams, warn?: boolean, tip?: EditorTextKey): void;
  sayError(e: unknown): void;
  /** What the app changes in the toolbar of this kind of file. */
  toolbar(kind: keyof OfficeToolbar): ToolbarSetup | undefined;
  /** The app's own way to ask; undefined: the dialogs of this package. */
  questions(): SheetQuestions | undefined;
  openLink(address: string): Promise<void>;
  /**
   * The editor's way to save what is typed. `waits`: a text that only the person sends or saves: a comment of a document, or
   * what is typed in the box of a cell. A copy goes without it, but closing would lose it. `open`: a cell is being typed in.
   * Returns what takes it back.
   */
  onFinish(finish: Finish, waits?: () => Waiting, open?: () => boolean): () => void;
  canClose(closing?: Closing): Promise<boolean>;
  /** A text is left that closing would lose: one that was not saved, is being typed in a cell, or is sent by the person only. Reactive. */
  waiting(): boolean;
  /** Writes what is typed. False when a text could not be: the reason is said. */
  allWritten(): Promise<boolean>;
  /** The name of the saved copy; null when there is none. */
  saveCopy(): Promise<string | null>;
  /** Saves an older file as `.xlsx`. The copy opens at the cell `at`. */
  copyAsXlsx(at?: CellPlace): Promise<void>;
  /** Saves a `.csv` or `.tsv` as `.ods` and opens the copy. */
  copyAsOds(): Promise<void>;
  /** Saves a `.doc` as `.docx`, a `.ppt` as `.pptx`, and opens the copy. */
  copyAsNewer(): Promise<void>;
  /** Asks whether the file has a password now. */
  markPassword(): void;
  /** Why the editor shows nothing of the file, null once it does. `locked`: it only waits for its password. */
  unreadable(why: string | null, locked?: boolean): void;
  /** An own write gave the file this version. */
  wrote(version: string): void;
  /** The file is not freed before `call`, a write or all the last ones, has ended. */
  writing(call: Promise<unknown>): void;
  /** The editor is gone: its file is freed. */
  leave(): Promise<void>;
}

export function createOffice(o: OfficeOptions): Office {
  const { words } = o;
  const { t, errorText } = words;
  const file: OpenFile = reactive({ ...o.file, startAt: o.startAt, outside: undefined, viewOnly: false, gone: false, saving: false, unsaved: false, unread: false, password: false });

  const tell = (notice: OfficeNotice) => (o.app().notice ?? o.notice)(notice);
  const say: Office["say"] = (key, params, warn = false, tip) => tell({ text: t(key, params), warn, tip: tip && t(tip) });
  function sayError(e: unknown) {
    const text = errorText(e);
    tell({ text, warn: true });
    o.failed(text, isOfficeError(e) ? e.code : undefined);
  }

  function markPassword() {
    void commands.hasPassword(file.id).then(
      (has) => (file.password = has === true),
      () => {},
    );
  }

  let finisher: { finish: Finish; waits: () => Waiting; open: () => boolean } | null = null;

  /** Whether everything typed into the file is in it now. If not, the reason is said. */
  async function finished(closing?: Closing, copy = false): Promise<boolean> {
    const done: boolean | Dropped = await (finisher?.finish(closing, copy) ?? true);
    if (done === true) return true;
    o.attention();
    const { name } = file;
    // Nothing else has the text any more.
    const dropped = done ? `\n${t("text_dropped", { value: done.text, place: name })}` : "";
    tell({ text: t("stays_open", { name }) + dropped, warn: true });
    return false;
  }

  async function mayClose(closing?: Closing): Promise<boolean> {
    if (!(await finished(closing))) return false;
    const waiting = finisher?.waits();
    if (!waiting) return true;
    o.attention();
    const { name } = file;
    if (typeof waiting === "string") say("comment_waits", { name, value: waiting }, true);
    else say("box_waits", { name, ...waiting }, true);
    return false;
  }
  const canClose: Office["canClose"] = (closing) =>
    mayClose(closing).catch((e: unknown) => {
      sayError(e);
      return false;
    });

  /** Hands a copy to the app, or lets it go: the plugin has opened it. */
  function openCopy(copy: OfficeFile, at?: CellPlace) {
    const { openCopy: take } = o.app();
    if (take) take(copy, at);
    else void commands.close(copy.id).catch(() => {});
  }

  /** A copy is being made: a second click asks for no second dialog. */
  let copying = false;
  async function copied<T>(make: () => Promise<T>): Promise<T | null> {
    if (copying) return null;
    copying = true;
    try {
      return await make();
    } catch (e) {
      sayError(e);
      return null;
    } finally {
      copying = false;
    }
  }

  const saveCopy = () =>
    copied(async () => {
      if (!(await finished())) return null;
      const copy = await commands.saveCopy(file.id);
      if (!copy) return null;
      openCopy(copy);
      say("copy_saved", { name: copy.name });
      return copy.name;
    });

  async function withoutPassword(): Promise<boolean> {
    const question = { title: t("copy_unprotected_title"), message: t("copy_unprotected_message"), confirmLabel: t("copy_unprotected_confirm"), cancelLabel: t("cancel") };
    const { questions } = o.app();
    if (questions) return questions.confirm({ ...question, destructive: true });
    const { askConfirm } = await import("../grid-controls/confirm");
    return (await askConfirm({ kind: "confirm", ...question, start: "cancel" }, o.context)) === "confirm";
  }

  /** Makes a copy that cannot keep the password, once the person agreed to that. */
  async function agreed<T>(make: (unprotected: boolean) => Promise<T | null>): Promise<T | null> {
    return make(false).catch(async (e: unknown) => {
      if (!isOfficeError(e) || e.code !== "crypto_copy_unprotected") throw e;
      return (await withoutPassword()) ? make(true) : null;
    });
  }

  /** Saves the file as another type. What `make` gives opens. */
  async function copyAs(make: () => Promise<OfficeFile | null>): Promise<void> {
    await copied(async () => {
      if (!(await finished(undefined, true))) return;
      const copy = await make();
      if (!copy) return;
      openCopy(copy);
      say("copy_saved", { name: copy.name });
    });
  }
  const copyAsNewer: Office["copyAsNewer"] = () => copyAs(() => agreed((unprotected) => commands.copyAsNewer(file.id, unprotected)));
  const copyAsOds: Office["copyAsOds"] = () => copyAs(() => commands.copyAsOds(file.id, o.locale.value));

  const copyAsXlsx: Office["copyAsXlsx"] = async (at) => {
    await copied(async () => {
      if (!(await finished(undefined, true))) return;
      const done = await agreed((unprotected) => commands.copyAsXlsx(file.id, unprotected, o.locale.value));
      if (!done) return;
      openCopy(done.file, at);
      say(done.macrosDropped ? "copy_without_macros" : "copy_saved", { name: done.file.name }, done.macrosDropped);
    });
  };

  const self: Shown = {
    changed(version, byProgram) {
      file.outside = version;
      if (!byProgram) return;
      file.gone = false;
      markPassword();
      say("file_changed", { name: file.name });
    },
    gone() {
      file.gone = true;
      say("file_gone", { name: file.name }, true);
    },
    canClose,
  };
  const end = show(file.id, self);
  const writes = new Set<Promise<unknown>>();

  return {
    ...words,
    file,
    locale: o.locale,
    dark: o.dark,
    settings: o.settings,
    debug: o.debug,
    viewer: o.viewer,
    signature: () => o.author()?.trim() || t("author_default"),
    say,
    sayError,
    allWritten: () => finished(),
    toolbar: (kind) => o.toolbar?.()[kind],
    questions: () => o.app().questions,
    openLink: async (address) => (o.app().openLink ?? commands.openLink)(address),
    onFinish(finish, waits = () => null, open = () => false) {
      const mine = (finisher = { finish, waits, open });
      return () => void (finisher === mine && (finisher = null));
    },
    canClose,
    waiting: () => file.unsaved || !!finisher?.open() || !!finisher?.waits(),
    saveCopy,
    copyAsXlsx,
    copyAsNewer,
    copyAsOds,
    markPassword,
    unreadable(why, locked = false) {
      file.unread = why !== null;
      if (why !== null && !locked) o.failed(why);
    },
    wrote: (version) => wrote(file.id, version, self),
    writing(call) {
      writes.add(call);
      const ended = () => void writes.delete(call);
      call.then(ended, ended);
    },
    async leave() {
      while (writes.size) await Promise.allSettled([...writes]);
      await end();
    },
  };
}
