/** Light, dark, or as the system. The package's stylesheet reads `data-theme`. */
import { computed, ref, watch } from "vue";

export const THEMES = ["system", "light", "dark"] as const;
export type Theme = (typeof THEMES)[number];

const KEY = "studio_theme";

function stored(): Theme {
  try {
    const value = localStorage.getItem(KEY);
    return THEMES.find((name) => name === value) ?? "system";
  } catch {
    return "system";
  }
}

const system = typeof matchMedia === "function" ? matchMedia("(prefers-color-scheme: dark)") : null;
const systemDark = ref(system?.matches ?? false);

export const theme = ref<Theme>(stored());
export const dark = computed(() => (theme.value === "system" ? systemDark.value : theme.value === "dark"));

/** Shows the theme and keeps the choice. Called once. */
export function followTheme() {
  system?.addEventListener("change", (e) => (systemDark.value = e.matches));
  watch(dark, (on) => (document.documentElement.dataset.theme = on ? "dark" : "light"), { immediate: true });
  watch(theme, (choice) => {
    try {
      localStorage.setItem(KEY, choice);
    } catch {
      // No storage: the choice holds until the app closes.
    }
  });
}
