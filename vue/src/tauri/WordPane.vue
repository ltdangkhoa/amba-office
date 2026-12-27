<script setup lang="ts">
/** One open document in the Word editor. The pane stays mounted while another file is shown, so its place, zoom and undo steps are kept. */
import { ContextMenu } from "amba-office-vue";
import { provideWordPort, WordEditor, type WordMenuRequest, type WordTextKey } from "amba-office-vue/word";
import { nextTick, onMounted, ref, shallowRef, useTemplateRef, watch } from "vue";
import type { OpenFile } from "./host/files";
import { useLocked } from "./host/password";
import { useWordPort } from "./host/wordPort";
import { t } from "./i18n";
import PasswordPane from "./PasswordPane.vue";

const props = defineProps<{ file: OpenFile; shown: boolean }>();
// A pane shows one file for its whole life.
const { file } = props;
/** The file opens with its password only. */
const { locked, errorText } = useLocked();
const editor = useTemplateRef<InstanceType<typeof WordEditor>>("editor");
provideWordPort<WordTextKey>(useWordPort(file, () => !!editor.value?.editor.held.value?.view.value, errorText));

/** Why the file could not be laid out. */
const failed = ref<string | null>(null);
watch(failed, (why) => (file.unread = why !== null));
const menu = shallowRef<WordMenuRequest | null>(null);
// Another program wrote the file: it may be readable now.
watch(
  () => file.outside,
  () => (failed.value = null),
);

const pane = useTemplateRef<HTMLElement>("pane");
/** The keys go to the text, as before the person left. */
function focus() {
  const pages = pane.value?.querySelector<HTMLElement>(".word-pages-viewer");
  if (pages && !pages.contains(document.activeElement)) (pages.querySelector<HTMLElement>("[data-testid='word-type-input']") ?? pages).focus({ preventScroll: true });
}
/** Its password was right: the editor reads the file again. */
async function unlocked() {
  failed.value = null;
  await nextTick();
  if (props.shown) focus();
}

onMounted(() => props.shown && focus());
watch(
  () => props.shown,
  async (shown) => {
    menu.value = null;
    if (!shown) return;
    await nextTick();
    focus();
  },
);
</script>

<template>
  <section ref="pane" class="pane" :class="{ away: !shown }" :inert="!shown" :aria-hidden="!shown" data-testid="studio-pane" :data-id="file.id">
    <PasswordPane v-if="failed && locked" :file="file" :shown="shown" @unlocked="unlocked" />
    <p v-else-if="failed" class="pane-state" role="alert">{{ failed }}</p>
    <WordEditor v-else ref="editor" class="pane-editor" :read-only="!!file.readOnly" @fallback="failed = $event" @request-context-menu="menu = $event" />
    <ContextMenu v-if="menu?.items?.length" :at="menu" :items="menu.items" :label="t('menu')" @close="menu = null" />
  </section>
</template>
