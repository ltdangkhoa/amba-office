<script setup lang="ts">
/** The colour grid of a format bar colour control: no colour (unless `required`), the palette, recent colours. `pick("")` is no colour. */
import { PALETTE } from "./formatBar";

defineProps<{ value: string | null; recent: string[]; noneLabel: string; recentLabel: string; required?: boolean }>();
const emit = defineEmits<{ (e: "pick", color: string): void }>();

const SWATCH =
  "fb-swatch ao:w-[16px] ao:h-[16px] ao:rounded-[2px] ao:shadow-[inset_0_0_0_1px_rgb(0_0_0/0.15)] ao:hover:outline-2 ao:hover:outline-primary ao:hover:outline-offset-1";
const SWATCH_ON = "on ao:outline-2 ao:outline-primary ao:outline-offset-1";
/** "No colour": a red stroke across the surface colour. */
const NONE_BG =
  "linear-gradient(135deg, transparent 45%, var(--ao-color-destructive) 45%, var(--ao-color-destructive) 55%, transparent 55%), var(--ao-color-popover)";
</script>

<template>
  <div class="fb-palette ao:flex ao:flex-col ao:gap-[2px] ao:p-[2px]">
    <button
      v-if="!required"
      type="button"
      class="fb-none ao:flex ao:items-center ao:text-[12px] ao:px-[4px] ao:py-[3px] ao:rounded-[4px] ao:text-foreground ao:hover:bg-muted"
      data-testid="fb-color-none"
      @click="emit('pick', '')"
    >
      <span :class="[SWATCH, 'none ao:inline-block ao:mr-[6px] ao:align-middle']" :style="{ background: NONE_BG }"></span>{{ noneLabel }}
    </button>
    <div v-for="(row, i) in PALETTE" :key="i" class="fb-row ao:flex ao:gap-[2px]" :class="{ 'gap ao:mt-[4px]': i === 1 || i === PALETTE.length - 1 }">
      <button
        v-for="c in row"
        :key="c"
        type="button"
        :class="[SWATCH, value === c && SWATCH_ON]"
        :style="{ background: `#${c}` }"
        :title="`#${c}`"
        :aria-label="`#${c}`"
        :data-testid="`fb-color-${c}`"
        @click="emit('pick', c)"
      ></button>
    </div>
    <template v-if="recent.length">
      <div class="fb-recent-label ao:mt-[4px] ao:text-[12px] ao:text-muted-foreground">{{ recentLabel }}</div>
      <div class="fb-row ao:flex ao:gap-[2px]">
        <button v-for="c in recent" :key="c" type="button" :class="SWATCH" :style="{ background: `#${c}` }" :title="`#${c}`" :aria-label="`#${c}`" @click="emit('pick', c)"></button>
      </div>
    </template>
  </div>
</template>
