/** The texts of the window in the studio's four languages. Those of the editors come with their package. */
import { loadedTexts, sheetText } from "amba-office-vue/tauri/internal";
import type { SheetTextKey, SheetTextParams } from "amba-office-vue/sheet";
import { NUMBERS_EN_US, type NumberLocale, type OfficeLocale } from "amba-office-render";
import { computed, ref } from "vue";
import { en } from "./window.en";
import { ja } from "./window.ja";
import { ko } from "./window.ko";
import { vi } from "./window.vi";

export type TextKey = keyof typeof en;
export type Texts = Record<TextKey, string>;

export const catalogues = { vi, en, ja, ko } satisfies Record<string, Texts>;
export type Language = keyof typeof catalogues;

/** Each language in its own words. */
export const LANGUAGES: { code: Language; name: string }[] = [
  { code: "vi", name: "Tiếng Việt" },
  { code: "en", name: "English" },
  { code: "ja", name: "日本語" },
  { code: "ko", name: "한국어" },
];

const KEY = "studio_language";

/** The language a tag such as `vi-VN` stands for, if the studio has it. */
export function languageOf(tag: string | null | undefined): Language | null {
  const code = tag?.toLowerCase().split(/[-_]/)[0];
  return LANGUAGES.find((l) => l.code === code)?.code ?? null;
}

function stored(): Language | null {
  try {
    return languageOf(localStorage.getItem(KEY));
  } catch {
    return null;
  }
}

const current = ref<Language>(stored() ?? "en");
export const language = computed(() => current.value);

/** The first start follows the system; a choice made in the app stays. */
export function startLanguage(system: string | null) {
  current.value = stored() ?? languageOf(system) ?? "en";
}

/** How the person writes numbers and dates: not a matter of the language. */
const numbers = ref<NumberLocale>(NUMBERS_EN_US);

/** The signs of this computer's region; those of US English where it does not say them. */
export function startNumbers(region: NumberLocale | null) {
  numbers.value = region ?? NUMBERS_EN_US;
}

/** What the editors and the engine get: the language with the signs. */
export const locale = computed<OfficeLocale>(() => ({ language: current.value, numbers: numbers.value }));

export function chooseLanguage(code: Language) {
  current.value = code;
  try {
    localStorage.setItem(KEY, code);
  } catch {
    // No storage: the choice holds until the app closes.
  }
}

export function t(key: TextKey, params: Record<string, string> = {}): string {
  return catalogues[current.value][key].replace(/\{(\w+)\}/g, (all, name: string) => params[name] ?? all);
}

/** A text of the sheet editor, for the tests in the running app. */
export const sheetT = (key: SheetTextKey, params?: SheetTextParams): string => sheetText(key, params, loadedTexts(current.value).sheet);
