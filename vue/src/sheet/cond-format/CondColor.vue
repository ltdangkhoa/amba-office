<script setup lang="ts">
/** A colour and the palette it is picked from, which opens below it. */
import { ref } from "vue";
import { FormatBarPalette } from "../../format-bar";

defineProps<{ modelValue: string | null; label: string; noneLabel?: string; testid: string }>();
const emit = defineEmits<{ (e: "update:modelValue", color: string | null): void }>();
const open = ref(false);
function pick(color: string) {
  emit("update:modelValue", color || null);
  open.value = false;
}
/** Esc closes the palette, not the dialog. */
function onKey(e: KeyboardEvent) {
  if (e.key !== "Escape" || !open.value) return;
  e.stopPropagation();
  e.preventDefault();
  open.value = false;
}
</script>

<template>
  <span class="ao:relative ao:inline-flex" @keydown="onKey">
    <button
      type="button"
      class="cf-color ao:flex ao:items-center ao:gap-[6px] ao:py-[2px] ao:px-[6px] ao:text-[12px] ao:border ao:border-border ao:rounded-[4px] ao:hover:bg-muted"
      :aria-label="label"
      :aria-expanded="open"
      :title="label"
      :data-testid="testid"
      @click="open = !open"
    >
      <span class="ao:w-[14px] ao:h-[14px] ao:rounded-[2px] ao:border ao:border-border" :style="{ background: modelValue ? `#${modelValue}` : 'transparent' }"></span>
      <slot></slot>
    </button>
    <div v-if="open" class="ao:absolute ao:top-full ao:left-0 ao:z-30 ao:mt-[2px] ao:p-[4px] ao:bg-popover ao:border ao:border-border ao:rounded-[6px] ao:[box-shadow:0_6px_20px_rgb(0_0_0/18%)]">
      <FormatBarPalette :value="modelValue" :recent="[]" :none-label="noneLabel ?? ''" recent-label="" :required="!noneLabel" @pick="pick" />
    </div>
  </span>
</template>
