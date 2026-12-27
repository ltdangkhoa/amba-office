<!-- What an app does with the editors in a template, and wrong uses that must stay errors. -->
<script setup lang="ts">
import { SelectionStatsBar, type SelectionStats } from "amba-office-vue";
import { SheetEditor, type SheetShell } from "amba-office-vue/sheet";
import { SlideEditor } from "amba-office-vue/slides";
import { OfficeEditor, type OfficeState } from "amba-office-vue/tauri";
import { WordEditor } from "amba-office-vue/word";
import { ref, useTemplateRef } from "vue";

defineProps<{ shell: SheetShell; stats: SelectionStats & { mode: string } }>();
const state = ref<OfficeState>("opening");
const page = ref(0);
const office = useTemplateRef("office");
const word = useTemplateRef("word");
const slides = useTemplateRef("slides");

export type Page = NonNullable<typeof word.value>["currentPage"];
async function close(): Promise<boolean> {
  // @ts-expect-error it exposes no such function
  office.value?.close();
  // @ts-expect-error it exposes no such value
  word.value?.currentSlide;
  page.value = word.value?.currentPage ?? slides.value?.current ?? 0;
  return (await office.value?.canClose()) ?? true;
}
</script>

<template>
  <button @click="close">{{ state }} {{ page }}</button>
  <OfficeEditor ref="office" path="/files/Budget.xlsx" author="Kim" :start-at="{ sheet: 'Sheet1', row: 0, col: 0 }" @state="(now, details) => ((state = now), details.text.trim())" />
  <!-- @vue-expect-error a path is a text -->
  <OfficeEditor :path="1" />
  <!-- @vue-expect-error the state is not a number -->
  <OfficeEditor @state="(now) => (page = now)" />

  <SheetEditor :shell="shell" has-chips>
    <template #chips>1</template>
    <template #dock>2</template>
  </SheetEditor>
  <!-- @vue-expect-error it needs a shell -->
  <SheetEditor />

  <WordEditor ref="word" read-only :initial-scroll-top="10" @scroll="(top) => (page = top)" />
  <!-- @vue-expect-error a number -->
  <WordEditor initial-scroll-top="10" />

  <SlideEditor ref="slides" :initial-slide-index="1" @update:slide-index="(index) => (page = index)" />
  <!-- @vue-expect-error a number -->
  <SlideEditor initial-slide-index="1" />

  <!-- Generic: `statText` gets the app's own type. -->
  <SelectionStatsBar :stats="stats" :shown="['sum']" :stat-text="(own) => own.mode" />
  <!-- @vue-expect-error the app's type has no such value -->
  <SelectionStatsBar :stats="stats" :shown="['sum']" :stat-text="(own) => own.modes" />
</template>
