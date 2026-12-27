<script setup lang="ts">
/**
 * The size picker of a format bar `grid` control (insert table): hover or arrow keys size a
 * rows × columns grid (up to 10 × 8, like Word and Google Docs), a click or Enter picks it.
 * The two number fields below take larger sizes from the keyboard (Enter inserts).
 */
import { computed, ref } from "vue";
import { cn } from "../lib/cn";
import { GRID_COLS, GRID_ROWS } from "./formatBar";

const props = defineProps<{ rowsLabel: string; colsLabel: string; insertLabel: string; maxRows: number; maxCols: number; testid?: string }>();
const emit = defineEmits<{ (e: "pick", rows: number, cols: number): void }>();

const hover = ref<[number, number]>([1, 1]);
const rows = ref(3);
const cols = ref(3);

const size = computed(() => `${hover.value[0]} × ${hover.value[1]}`);

function clampInt(v: number, max: number): number {
  return Number.isFinite(v) ? Math.min(max, Math.max(1, Math.floor(v))) : 1;
}

function onKey(e: KeyboardEvent) {
  const [r, c] = hover.value;
  if (e.key === "ArrowDown") hover.value = [Math.min(GRID_ROWS, r + 1), c];
  else if (e.key === "ArrowUp") hover.value = [Math.max(1, r - 1), c];
  else if (e.key === "ArrowRight") hover.value = [r, Math.min(GRID_COLS, c + 1)];
  else if (e.key === "ArrowLeft") hover.value = [r, Math.max(1, c - 1)];
  else if (e.key === "Enter" || e.key === " ") emit("pick", r, c);
  else return;
  e.preventDefault();
}

function submitFields() {
  emit("pick", clampInt(rows.value, props.maxRows), clampInt(cols.value, props.maxCols));
}

const CELL = "fb-tbl-cell ao:w-[16px] ao:h-[16px] ao:rounded-[2px] ao:border ao:border-border ao:bg-popover";
const CELL_ON = "on ao:border-primary ao:bg-primary/25";
const LABEL = "ao:flex ao:flex-col ao:gap-[2px] ao:text-muted-foreground";
const INPUT =
  "ao:w-[52px] ao:h-[24px] ao:px-[6px] ao:rounded-[4px] ao:border ao:border-border ao:bg-muted ao:text-foreground ao:outline-hidden ao:focus:border-primary";
</script>

<template>
  <div class="fb-tbl ao:flex ao:flex-col ao:gap-[6px] ao:p-[4px]">
    <div class="fb-tbl-size ao:text-[12px] ao:text-muted-foreground ao:text-center" :data-testid="`${testid ?? 'fb-grid'}-size`" aria-live="polite">{{ size }}</div>
    <div
      class="fb-tbl-grid ao:flex ao:flex-col ao:gap-[2px] ao:outline-hidden ao:focus-visible:shadow-[0_0_0_2px_var(--ao-color-primary)] ao:focus-visible:rounded-[3px]"
      role="grid"
      tabindex="0"
      :aria-label="`${rowsLabel} × ${colsLabel}: ${size}`"
      :data-testid="testid ? `${testid}-grid` : 'fb-grid'"
      @keydown="onKey"
    >
      <div v-for="r in GRID_ROWS" :key="r" class="fb-tbl-row ao:flex ao:gap-[2px]" role="row">
        <button
          v-for="c in GRID_COLS"
          :key="c"
          type="button"
          role="gridcell"
          tabindex="-1"
          :class="cn(CELL, r <= hover[0] && c <= hover[1] && CELL_ON)"
          :aria-label="`${r} × ${c}`"
          :data-testid="`${testid ?? 'fb-grid'}-${r}x${c}`"
          @pointerenter="hover = [r, c]"
          @mouseenter="hover = [r, c]"
          @click="emit('pick', r, c)"
        ></button>
      </div>
    </div>
    <form class="fb-tbl-fields ao:flex ao:items-end ao:gap-[6px] ao:text-[12px]" @submit.prevent="submitFields">
      <label :class="LABEL">
        <span>{{ rowsLabel }}</span>
        <input v-model.number="rows" type="number" min="1" :max="maxRows" inputmode="numeric" :class="INPUT" data-testid="fb-grid-rows" />
      </label>
      <label :class="LABEL">
        <span>{{ colsLabel }}</span>
        <input v-model.number="cols" type="number" min="1" :max="maxCols" inputmode="numeric" :class="INPUT" data-testid="fb-grid-cols" />
      </label>
      <button
        type="submit"
        class="fb-tbl-ok ao:h-[24px] ao:px-[10px] ao:rounded-[4px] ao:bg-primary ao:text-primary-foreground ao:text-[12px] ao:hover:brightness-[1.08]"
        data-testid="fb-grid-insert"
      >{{ insertLabel }}</button>
    </form>
  </div>
</template>
