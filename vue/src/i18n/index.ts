import { type App, computed, type ComputedRef, inject, type InjectionKey, isRef, type MaybeRefOrGetter, provide, type Ref, ref, toValue } from "vue";
import { systemKeys } from "../lib/systemKeys";
import { defaultMessages, en, type OfficeMessageKey, type OfficeMessages } from "./messages";

export { defaultMessages, en, vi, type OfficeMessageKey, type OfficeMessages } from "./messages";

export interface OfficeI18n {
  /** The active locale, e.g. "vi" or "en-US". */
  locale: ComputedRef<string>;
  /**
   * The string for `key` in the active locale, then its language ("en" for "en-US"), then
   * English; `{name}` placeholders take the matching `params` value.
   */
  t: (key: OfficeMessageKey, params?: OfficeMessageParams) => string;
}

/** Values for a message's `{name}` placeholders. */
export type OfficeMessageParams = Record<string, string | number>;

function fill(text: string, params?: OfficeMessageParams): string {
  if (!params) return text;
  return text.replace(/\{(\w+)\}/g, (all, name: string) => (name in params ? String(params[name]) : all));
}

const KEY: InjectionKey<OfficeI18n> = Symbol("amba-office-vue.i18n");

function createOfficeI18n(locale: Ref<string> | string, messages: MaybeRefOrGetter<Record<string, OfficeMessages>> = {}): OfficeI18n {
  const current = isRef(locale) ? locale : ref(locale);
  const catalogues = computed(() => {
    const all: Record<string, OfficeMessages> = { ...defaultMessages };
    for (const [code, strings] of Object.entries(toValue(messages))) all[code] = { ...all[code], ...strings };
    return all;
  });
  const lookup = (code: string, key: OfficeMessageKey) => catalogues.value[code]?.[key];
  return {
    locale: computed(() => current.value),
    t: (key, params) => {
      const code = current.value;
      return fill(systemKeys(lookup(code, key) ?? lookup(code.split("-")[0], key) ?? en[key]), params);
    },
  };
}

/**
 * Gives the package's components a locale and, optionally, extra or replacement strings per
 * locale; as a ref or a getter they may come later. Pass a ref to follow the host's language. Call it in a root component's `setup`, or
 * pass the app as the third argument to provide it app-wide before mounting.
 */
export function provideOfficeI18n(
  locale: Ref<string> | string,
  messages: MaybeRefOrGetter<Record<string, OfficeMessages>> = {},
  app?: App,
): OfficeI18n {
  const i18n = createOfficeI18n(locale, messages);
  if (app) app.provide(KEY, i18n);
  else provide(KEY, i18n);
  return i18n;
}

let fallback: OfficeI18n | null = null;

/** The provided i18n, or English when no ancestor called `provideOfficeI18n`. */
export function useOfficeI18n(): OfficeI18n {
  return inject(KEY, null) ?? (fallback ??= createOfficeI18n("en"));
}
