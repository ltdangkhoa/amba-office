/** Which tab of a toolbar is open, and whether its row of commands is folded away. */
import { computed, ref, watch } from "vue";
import type { ToolTab } from "./toolTabs";

/** A tab that comes back this soon was only away while the pages were laid out: it is open again. */
const BACK_MS = 1000;

export function useTabChoice(tabs: () => ToolTab[]) {
  /** The person's choice. */
  const chosen = ref<string | null>(null);
  /** The last choice that does not come and go with the selection. */
  const steady = ref<string | null>(null);
  const folded = ref(false);
  let left: { id: string; at: number } | null = null;

  const has = (id: string | null) => id !== null && tabs().some((t) => t.id === id);
  const open = computed(() => [chosen.value, steady.value].find(has) ?? tabs()[0]?.id ?? null);

  watch(
    () => tabs().map((t) => t.id).join("\n"),
    () => {
      if (left && has(left.id)) {
        if (Date.now() - left.at < BACK_MS) chosen.value = left.id;
        left = null;
      } else if (chosen.value && chosen.value !== steady.value && !has(chosen.value)) {
        left = { id: chosen.value, at: Date.now() };
        chosen.value = steady.value;
      }
    },
    { flush: "sync" },
  );

  function choose(id: string) {
    chosen.value = id;
    left = null;
    if (!tabs().find((t) => t.id === id)?.context) steady.value = id;
  }

  /** A double-click starts with a click, which unfolds: it folds only what was open before that. */
  let wasFolded = false;
  function click(id: string, count: number) {
    if (count <= 1) wasFolded = folded.value;
    folded.value = false;
    choose(id);
  }
  function doubleClick() {
    folded.value = !wasFolded;
  }

  return { open, folded, choose, click, doubleClick };
}
