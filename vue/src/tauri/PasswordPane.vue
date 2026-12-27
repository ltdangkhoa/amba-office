<script setup lang="ts">
/** Stands in the place of the editor while a file opens with its password only. */
import { PasswordPrompt } from "../password";
import { nextTick, useTemplateRef, watch } from "vue";
import type { Office } from "./office";
import { tryPassword } from "./password";

const props = defineProps<{ office: Office; shown: boolean }>();
const { file } = props.office;
const emit = defineEmits<{ unlocked: [] }>();

const prompt = useTemplateRef<InstanceType<typeof PasswordPrompt>>("prompt");
watch(
  () => props.shown,
  async (shown) => {
    await nextTick();
    if (shown) prompt.value?.focus();
  },
);
</script>

<template>
  <div class="pane-state pane-password">
    <PasswordPrompt
      :key="file.outside"
      ref="prompt"
      :name="file.name"
      :autofocus="shown"
      :unlock="(password: string, signal: AbortSignal) => tryPassword(office, password, signal)"
      @unlocked="emit('unlocked')"
    />
  </div>
</template>
