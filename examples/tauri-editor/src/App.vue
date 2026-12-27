<script setup lang="ts">
import { guardWindow, OfficeEditor } from "amba-office-vue/tauri";
import { ref, useTemplateRef } from "vue";

defineProps<{ folder: string }>();
const name = ref("Budget.xlsx");
const state = ref("");
const editor = useTemplateRef("editor");
void guardWindow(); // The window stays open while something is not saved.

async function show(next: string) {
  if (await editor.value?.canClose()) name.value = next;
}
</script>

<template>
  <header>
    <button v-for="file in ['Budget.xlsx', 'Plan.pptx']" :key="file" @click="show(file)">{{ file }}</button>
    <button @click="editor?.saveCopy()">Save a copy</button> {{ state }}
  </header>
  <main><OfficeEditor ref="editor" :path="`${folder}/${name}`" @state="(_, now) => (state = now.text)" /></main>
</template>
