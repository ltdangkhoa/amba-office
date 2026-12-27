/** The name that new notes and replies are signed with: the person types it in the window. The system is not asked. */
import { computed, ref, watch } from "vue";
import { t } from "../i18n";

const KEY = "studio_author";

/** As the Rust side takes it, `MAX_AUTHOR`. */
export const AUTHOR_LENGTH = 60;

function stored(): string {
  try {
    return localStorage.getItem(KEY) ?? "";
  } catch {
    return "";
  }
}

export const author = ref(stored());

watch(author, (name) => {
  try {
    localStorage.setItem(KEY, name.trim());
  } catch {
    // No storage: the name holds until the app closes.
  }
});

/** The name to sign with: a neutral one until the person gives theirs. */
export const signature = computed(() => author.value.trim() || t("author_default"));
