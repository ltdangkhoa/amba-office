<script setup lang="ts">
/**
 * A spreadsheet grid's floating find bar, at the top right over the grid: the find box, the
 * match count, ↑ ↓, the toggle of the replace row (`CellReplaceBar`, in the default slot) and ✕.
 * The search itself is the host's (`find`); the bar draws it.
 */
import { Icon } from "../icon";
import { useOfficeI18n } from "../i18n";
import type { CellFindPort, CellReplacePort } from "./cellFind";

const props = defineProps<{
  find: CellFindPort;
  /** The replace row's state; without it (or when not `editable`) there is no toggle. */
  replace?: CellReplacePort;
  editable: boolean;
}>();
const { t } = useOfficeI18n();
const find = props.find;

const BTN = "canvas-find-btn ao:inline-flex ao:items-center ao:justify-center ao:shrink-0 ao:w-[24px] ao:h-[24px] ao:rounded-[4px]";
const BTN_REST = "ao:text-muted-foreground ao:hover:bg-muted ao:hover:text-foreground";
const BTN_ON = "on ao:bg-primary/15 ao:text-primary";
const btnClass = (on = false) => [BTN, on ? BTN_ON : BTN_REST];
</script>

<template>
  <div
    class="canvas-findbar ao:absolute ao:top-[6px] ao:right-[18px] ao:z-20 ao:flex ao:flex-col ao:gap-0 ao:w-[400px] ao:max-w-[calc(100%-36px)] ao:py-[6px] ao:px-[8px] ao:text-[12px] ao:bg-card ao:text-foreground ao:border ao:border-border ao:rounded-[8px] ao:[box-shadow:0_6px_20px_rgb(0_0_0/18%)]"
    role="search"
    data-testid="canvas-findbar"
  >
    <div class="ao:flex ao:items-center ao:gap-1">
      <button
        v-if="editable && replace"
        type="button"
        :class="btnClass(replace.open.value)"
        :title="t('replace_toggle')"
        :aria-label="t('replace_toggle')"
        :aria-pressed="replace.open.value"
        data-testid="canvas-replace-toggle"
        @click="replace.open.value ? replace.close() : replace.show()"
      >
        <Icon icon="mdi:find-replace" width="16" />
      </button>
      <Icon icon="mdi:magnify" width="14" class="ao:text-muted-foreground ao:shrink-0" />
      <input
        :ref="(el) => (find.input.value = el as HTMLInputElement | null)"
        :value="find.query.value"
        type="search"
        class="canvas-find-input ao:flex-1 ao:min-w-[60px] ao:text-[12px] ao:py-[2px] ao:px-[6px] ao:rounded-[4px] ao:border ao:border-border ao:bg-muted ao:text-foreground ao:outline-none ao:focus:border-primary"
        data-testid="canvas-find"
        :placeholder="t('find_placeholder')"
        :title="t('find_hint')"
        :aria-label="t('find_hint')"
        @input="find.query.value = ($event.target as HTMLInputElement).value"
        @keydown="find.onKey"
      />
      <span v-if="find.query.value" class="canvas-find-count ao:text-[12px] ao:text-muted-foreground ao:whitespace-nowrap" data-testid="canvas-find-count">
        {{ find.matches.value.length ? t("find_count", { n: find.index.value + 1 || "–", total: find.total.value }) : t("find_none") }}
      </span>
      <button type="button" :class="btnClass()" :title="t('find_prev')" :aria-label="t('find_prev')" data-testid="canvas-find-prev" @click="find.prev()">
        <Icon icon="mdi:chevron-up" width="16" />
      </button>
      <button type="button" :class="btnClass()" :title="t('find_next')" :aria-label="t('find_next')" data-testid="canvas-find-next" @click="find.next()">
        <Icon icon="mdi:chevron-down" width="16" />
      </button>
      <button type="button" :class="btnClass()" :title="t('replace_close')" :aria-label="t('replace_close')" data-testid="canvas-find-close" @click="find.close()">
        <Icon icon="mdi:close" width="16" />
      </button>
    </div>
    <slot />
  </div>
</template>
