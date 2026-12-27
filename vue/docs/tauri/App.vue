<script setup lang="ts">
import "amba-office-vue/dist/amba-office-vue.css";
import "amba-office-vue/dist/word.css";
import "amba-office-vue/dist/slides.css";
import "amba-office-vue/dist/tauri.css";
import { guardWindow, OfficeEditor } from "amba-office-vue/tauri";
import { ref, useTemplateRef } from "vue";

const path = ref("/home/kim/Documents/Budget.xlsx");
const state = ref("");
const editor = useTemplateRef("editor");
guardWindow(); // The window stays open while something is not saved.

async function show(next: string) {
  if (await editor.value?.canClose()) path.value = next;
}
</script>

<template>
  <button @click="show('/home/kim/Documents/Letter.docx')">Letter</button>
  <button @click="editor?.saveCopy()">Save a copy</button> {{ state }}
  <OfficeEditor ref="editor" :path="path" author="Kim" language="vi" style="height: 90vh" @state="(_, now) => (state = now.text)" />
</template>
