/** The texts in the studio's four languages: its own, and those the packages do not bring. */
import type { OfficeMessages } from "amba-office-vue";
import { sheetText, type SheetMessages, type SheetTextKey, type SheetTextParams } from "amba-office-vue/sheet";
import { slideText, type SlideMessages, type SlideTextKey } from "amba-office-vue/slides";
import { wordText, type WordMessages, type WordTextKey } from "amba-office-vue/word";
import { NUMBERS_EN_US, type NumberLocale, type OfficeLocale } from "amba-office-render";
import { computed, ref } from "vue";
import type { StudioError } from "../host/commands";
import { en } from "./en";
import { ja } from "./ja";
import { ko } from "./ko";
import { office as officeJa } from "./office.ja";
import { office as officeKo } from "./office.ko";
import { sheet as sheetJa } from "./sheet.ja";
import { sheet as sheetKo } from "./sheet.ko";
import { sheet as sheetVi } from "./sheet.vi";
import { slides as slidesJa } from "./slides.ja";
import { slides as slidesKo } from "./slides.ko";
import { slides as slidesVi } from "./slides.vi";
import { vi } from "./vi";
import { word as wordEn } from "./word.en";
import { word as wordJa } from "./word.ja";
import { word as wordKo } from "./word.ko";
import { word as wordVi } from "./word.vi";

export type TextKey = keyof typeof en;
export type Texts = Record<TextKey, string>;

export const catalogues = { vi, en, ja, ko } satisfies Record<string, Texts>;
export type Language = keyof typeof catalogues;

/** The sheet editor's texts. English comes from the package. */
export const sheetTexts: Partial<Record<Language, SheetMessages>> = { vi: sheetVi, ja: sheetJa, ko: sheetKo };
/** The Word editor's texts. English comes from the package, but for what the studio offers in another way. */
export const wordTexts: Record<Language, Partial<WordMessages>> = { en: wordEn, vi: wordVi, ja: wordJa, ko: wordKo };
/** The slide editor's texts. English comes from the package. */
export const slideTexts: Partial<Record<Language, SlideMessages>> = { vi: slidesVi, ja: slidesJa, ko: slidesKo };
/** The texts of the package's other parts. English and Vietnamese come from the package. */
export const officeTexts: Record<string, OfficeMessages> = { ja: officeJa, ko: officeKo };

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

/** A text of the sheet editor. */
export const sheetT = (key: SheetTextKey, params?: SheetTextParams): string => sheetText(key, params, sheetTexts[current.value]);

/** A text of the Word editor. */
export const wordT = (key: WordTextKey, params?: Record<string, string | number>): string => wordText(key, params, wordTexts[current.value]);

/** A text of the slide editor. */
export const slideT = (key: SlideTextKey, params?: Record<string, string | number>): string => slideText(key, params, slideTexts[current.value]);

export function isStudioError(e: unknown): e is StudioError {
  return typeof e === "object" && e !== null && "kind" in e && "message" in e;
}

/** `errorText` of a document or a deck: the words for an edit that cannot be made speak of a sheet. */
export const documentErrorText = (e: unknown): string => (isStudioError(e) && e.code === "edit" ? t("error_invalid") : errorText(e));

/** A failure in the person's language. What the studio has no words for gets a general text, and the log its reason. */
export function errorText(e: unknown): string {
  const code = isStudioError(e) ? `error_${e.code}` : "";
  if (code in en) return t(code as TextKey);
  if (/_(unsupported|edit_failed)$/.test(code)) return t("binary_refused");
  if (/_(corrupt|not_\w+|too_old)$/.test(code)) return t("error_unreadable");
  console.error("No text for this error:", e);
  return t(isStudioError(e) && e.kind === "invalid" ? "error_invalid" : "error_failed");
}
