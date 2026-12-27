/** The texts of one editor, in the language of its person. */
import { computed, shallowRef, watch, type ComputedRef, type Ref } from "vue";
import type { OfficeMessages } from "../i18n";
import type { SheetMessages } from "../sheet/sheetMessages";
import type { SlideMessages } from "../slides/slideMessages";
import type { WordMessages } from "../word/wordMessages";
import type { OfficeError } from "./commands";
import { editorMessages, type EditorMessages, type EditorTextKey } from "./editorMessages";
import { word } from "./texts/word.en";

/** Texts by the part that shows them. Used for a whole language, and by an app to replace some words. */
export interface OfficeTexts {
  /** Saving, closing, errors. */
  editor?: Partial<EditorMessages>;
  sheet?: Partial<SheetMessages>;
  word?: Partial<WordMessages>;
  slides?: Partial<SlideMessages>;
  /** The parts the editors share: bars, dialogs, the password prompt. */
  parts?: OfficeMessages;
}

/** The languages beside English, each loaded when it is first shown. */
const LANGUAGES: Record<string, () => Promise<{ texts: OfficeTexts }>> = {
  vi: () => import("./texts/vi"),
  ja: () => import("./texts/ja"),
  ko: () => import("./texts/ko"),
};

const loaded = new Map<string, OfficeTexts>([["en", { word }]]);

/** The language of a tag such as `vi-VN` that there are texts for; English for any other. */
export function textLanguage(tag: string): string {
  const code = tag.toLowerCase().split(/[-_]/)[0];
  return Object.hasOwn(LANGUAGES, code) ? code : "en";
}

/** The texts of a language: what differs from English. */
export async function loadTexts(tag: string): Promise<OfficeTexts> {
  const code = textLanguage(tag);
  const known = loaded.get(code);
  if (known) return known;
  const { texts } = await LANGUAGES[code]();
  loaded.set(code, texts);
  return texts;
}

/** The same at once; empty when it is not loaded. */
export const loadedTexts = (tag: string): OfficeTexts => loaded.get(textLanguage(tag)) ?? {};

const merged = (own: OfficeTexts, more: OfficeTexts = {}): OfficeTexts => ({
  editor: { ...own.editor, ...more.editor },
  sheet: { ...own.sheet, ...more.sheet },
  word: { ...own.word, ...more.word },
  slides: { ...own.slides, ...more.slides },
  parts: { ...own.parts, ...more.parts },
});

export type TextParams = Record<string, string>;

export interface Words {
  /** The texts that are not the English ones. */
  texts: ComputedRef<OfficeTexts>;
  /** A text of the editor itself. */
  t(key: EditorTextKey, params?: TextParams): string;
  /** A failure in the person's language. What there are no words for gets a general text, and the log its reason. */
  errorText(e: unknown): string;
  /** `errorText` of a document or a deck: the words for an edit that cannot be made speak of a sheet. */
  documentErrorText(e: unknown): string;
}

export function isOfficeError(e: unknown): e is OfficeError {
  return typeof e === "object" && e !== null && "kind" in e && "message" in e;
}

/** The numbers of a failure as its text names them: bytes in MB. */
function shownParams({ code, params = {} }: OfficeError): Record<string, string> {
  if (code !== "too_large" && code !== "document_too_large") return params;
  const mb = (bytes: string) => String(Math.max(0.1, Math.round(Number(bytes) / 1024 / 102.4) / 10));
  return Object.fromEntries(Object.entries(params).map(([name, bytes]) => [name, mb(bytes)]));
}

/** `texts`: read again for every text, so a new language shows at once. */
export function wordsOf(texts: ComputedRef<OfficeTexts>): Words {
  const t: Words["t"] = (key, params = {}) => (texts.value.editor?.[key] ?? editorMessages[key]).replace(/\{(\w+)\}/g, (all, name: string) => params[name] ?? all);
  function errorText(e: unknown): string {
    const code = isOfficeError(e) ? `error_${e.code}` : "";
    if (isOfficeError(e) && code in editorMessages) {
      const said = t(code as EditorTextKey, shownParams(e));
      // A text with a number that the failure does not say is of no use.
      if (!/\{\w+\}/.test(said)) return said;
    }
    if (/_(unsupported|edit_failed)$/.test(code)) return t("binary_refused");
    if (/_(corrupt|not_\w+|too_old)$/.test(code)) return t("error_unreadable");
    console.error("No text for this error:", e);
    return t(isOfficeError(e) && e.kind === "invalid" ? "error_invalid" : "error_failed");
  }
  return { texts, t, errorText, documentErrorText: (e) => (isOfficeError(e) && e.code === "edit" ? t("error_invalid") : errorText(e)) };
}

/**
 * The words for `language`, with those of the app in place of ours. The old language stays until the new one is
 * loaded; `ready` ends with the first.
 */
export function useWords(language: () => string, replaced: () => OfficeTexts | undefined): Words & { ready: Promise<void>; language: Ref<string> } {
  const own = shallowRef(loadedTexts(language()));
  /** The language that `own` is in. */
  const shown = shallowRef(textLanguage(language()));
  async function follow() {
    const code = textLanguage(language());
    const show = (texts: OfficeTexts) => {
      if (code !== textLanguage(language())) return;
      own.value = texts;
      shown.value = code;
    };
    const known = loaded.get(code);
    if (known) return show(known);
    try {
      show(await loadTexts(code));
    } catch (e) {
      console.error("The texts of a language could not be loaded:", e);
    }
  }
  const ready = follow();
  watch(language, follow);
  return { ...wordsOf(computed(() => merged(own.value, replaced()))), ready, language: shown };
}

/** The text for the failure `e` of an own call, such as `openFiles`. */
export async function officeErrorText(e: unknown, language: string): Promise<string> {
  const texts = await loadTexts(language).catch(() => ({}));
  return wordsOf(computed(() => texts)).errorText(e);
}
