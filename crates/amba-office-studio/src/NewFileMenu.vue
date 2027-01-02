<script setup lang="ts">
/** The button for a new file and its three choices. */
import type { NewFileFormat } from "amba-office-vue/tauri";
import { nextTick, onBeforeUnmount, onMounted, ref, useTemplateRef } from "vue";
import { t } from "./i18n";

defineProps<{ disabled: boolean }>();
const emit = defineEmits<{ make: [format: NewFileFormat] }>();

const FORMATS = ["xlsx", "docx", "pptx"] as const;
const open = ref(false);
const root = useTemplateRef<HTMLElement>("root");
const button = useTemplateRef<HTMLButtonElement>("button");
const items = () => [...(root.value?.querySelectorAll<HTMLButtonElement>("[role=menuitem]") ?? [])];

async function toggle() {
  open.value = !open.value;
  await nextTick();
  items()[0]?.focus();
}

function close() {
  open.value = false;
  button.value?.focus();
}

function move(by: number) {
  const all = items();
  const at = all.indexOf(document.activeElement as HTMLButtonElement);
  all[(at + by + all.length) % all.length]?.focus();
}

function make(format: NewFileFormat) {
  close();
  emit("make", format);
}

const outside = (e: PointerEvent) => {
  if (!root.value?.contains(e.target as Node)) open.value = false;
};
onMounted(() => document.addEventListener("pointerdown", outside, true));
onBeforeUnmount(() => document.removeEventListener("pointerdown", outside, true));
</script>

<template>
  <span ref="root" class="new-file">
    <button ref="button" type="button" class="button" aria-haspopup="menu" :aria-expanded="open" :disabled="disabled" data-testid="studio-new" @click="toggle">{{ t("new_file") }}</button>
    <span v-if="open" class="menu" role="menu" :aria-label="t('new_file')" @keydown.esc.stop.prevent="close" @keydown.down.prevent="move(1)" @keydown.up.prevent="move(-1)" @keydown.tab="open = false">
      <button v-for="format in FORMATS" :key="format" type="button" role="menuitem" class="item" :data-testid="`studio-new-${format}`" @click="make(format)">{{ t(`new_${format}`) }} <span class="ending">.{{ format }}</span></button>
    </span>
  </span>
</template>
