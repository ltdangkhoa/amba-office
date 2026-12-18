<script setup lang="ts">
/**
 * The function list and the argument hint of a formula being typed, under the field with the
 * focus (the host's `anchor`, viewport pixels). The mouse never takes the focus from the field: a
 * click picks a function, a move highlights it.
 */
import { computed } from "vue";
import { useOfficeI18n } from "../i18n";
import type { FormulaHintListPort } from "./formulaBar";

const props = defineProps<{ hints: FormulaHintListPort }>();
const { t } = useOfficeI18n();

const style = computed(() => {
  const a = props.hints.anchor.value;
  return a ? { left: `${a.left}px`, top: `${a.top}px`, maxWidth: `${Math.max(240, a.width)}px` } : undefined;
});

const ITEM = "fx-item ao:flex ao:items-baseline ao:gap-[10px] ao:py-[3px] ao:px-[8px] ao:rounded-[4px] ao:cursor-pointer";
const ITEM_ACTIVE = `${ITEM} active ao:bg-primary-soft`;
const DESC = "fx-desc ao:text-muted-foreground ao:truncate";
</script>

<template>
  <div
    v-if="hints.anchor.value && (hints.open.value || hints.hint.value)"
    class="fx-pop ao:fixed ao:z-[60] ao:min-w-[220px] ao:text-[12px] ao:leading-[1.4] ao:text-foreground ao:bg-card ao:border ao:border-solid ao:border-border ao:rounded-[6px] ao:[box-shadow:0_4px_14px_rgb(0_0_0/18%)]"
    :style="style"
    @mousedown.prevent
  >
    <ul v-if="hints.open.value" class="fx-list ao:m-0 ao:p-[2px] ao:list-none" role="listbox" data-testid="formula-fn-list" :aria-label="t('formula_bar_fn_list')">
      <li
        v-for="(it, i) in hints.items.value"
        :key="it.name"
        :class="i === hints.index.value ? ITEM_ACTIVE : ITEM"
        role="option"
        :aria-selected="i === hints.index.value"
        data-testid="formula-fn-item"
        :data-name="it.name"
        :data-active="i === hints.index.value ? '1' : '0'"
        @click="hints.accept(i)"
        @mousemove="hints.index.value = i"
      >
        <span class="fx-name ao:font-mono ao:font-semibold ao:shrink-0">{{ it.name }}</span>
        <span :class="DESC">{{ it.text }}</span>
      </li>
    </ul>
    <div v-else-if="hints.hint.value" class="fx-hint ao:py-[4px] ao:px-[8px]" data-testid="formula-arg-hint">
      <div class="fx-sig ao:font-mono ao:whitespace-pre-wrap">
        <template v-for="(p, i) in hints.hint.value.parts" :key="i"
          ><b v-if="p.current" class="fx-cur ao:font-bold ao:text-primary" data-testid="formula-arg-current">{{ p.text }}</b
          ><span v-else>{{ p.text }}</span></template
        >
      </div>
      <div :class="DESC">{{ hints.hint.value.text }}</div>
    </div>
  </div>
</template>
