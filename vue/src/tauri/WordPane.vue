<script setup lang="ts">
/** One open document in the Word editor. The pane stays mounted while it is not shown, so its place, zoom and undo steps are kept. */
import { ContextMenu } from "../context-menu";
import { provideWordPort, WordEditor, type WordMenuRequest, type WordTextKey } from "../word";
import { nextTick, onMounted, ref, shallowRef, useTemplateRef, watch } from "vue";
import { commands } from "./commands";
import { useDocumentPdf } from "./documentPdf";
import type { Office } from "./office";
import { isReadOnly } from "./openFile";
import { useLocked } from "./password";
import PasswordPane from "./PasswordPane.vue";
import { useWordPort } from "./wordPort";

const props = defineProps<{ office: Office; shown: boolean }>();
// A pane shows one file for its whole life.
const { file, t } = props.office;
/** The file opens with its password only. */
const { locked, errorText } = useLocked(props.office);
const editor = useTemplateRef<InstanceType<typeof WordEditor>>("editor");
provideWordPort<WordTextKey>(useWordPort(props.office, () => !!editor.value?.editor.held.value?.view.value, errorText));

const { offered: pdfExport, exporting: exportingPdf, run: exportPdf } = useDocumentPdf(props.office, (markup: boolean) => commands.wordExportPdf(file.id, markup, props.office.locale.value.language));

/** Why the file could not be laid out. */
const failed = ref<string | null>(null);
watch(failed, (why) => props.office.unreadable(why, locked.value));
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

defineExpose({ focus, get view() { return editor.value?.view ?? null; } });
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
  <section ref="pane" class="office-pane">
    <PasswordPane v-if="failed && locked" :office="office" :shown="shown" @unlocked="unlocked" />
    <p v-else-if="failed" class="pane-state" role="alert">{{ failed }}</p>
    <WordEditor v-else ref="editor" class="office-pane-editor" :read-only="isReadOnly(file)" :legacy="file.format === 'doc'" save-copy :pdf-export="pdfExport" :exporting-pdf="exportingPdf" @export-pdf="exportPdf($event.markup)" @upgrade-legacy="office.copyAsNewer()" @fallback="failed = $event" @request-context-menu="menu = $event" />
    <ContextMenu v-if="menu?.items?.length" :at="menu" :items="menu.items" :label="t('menu')" @close="menu = null" />
  </section>
</template>
