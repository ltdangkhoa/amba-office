<script setup lang="ts">
/** One open deck in the slide editor. As the pane of a workbook, it stays mounted while it is not shown. */
import { ContextMenu } from "../context-menu";
import { provideSlidePort, SlideEditor, type DocumentMenuRequest } from "../slides";
import { nextTick, onMounted, ref, shallowRef, useTemplateRef, watch } from "vue";
import { commands } from "./commands";
import { deckCommands } from "./deckCommands";
import { useDocumentClosing } from "./documentClosing";
import { useDocumentPdf } from "./documentPdf";
import type { Office } from "./office";
import { isReadOnly } from "./openFile";
import { useLocked } from "./password";
import PasswordPane from "./PasswordPane.vue";
import { slidePort } from "./slidePort";

const props = defineProps<{ office: Office; shown: boolean }>();
// A pane shows one file for its whole life.
const { office } = props;
const { file, t } = office;

/** The file opens with its password only. */
const { locked, errorText } = useLocked(office);
const editor = useTemplateRef<InstanceType<typeof SlideEditor>>("editor");
/** The editor shows a text or notes that the file refused. */
const kept = () => !!(editor.value?.typing.held.value || editor.value?.notes.held.value);
const { closing, watchWrites } = useDocumentClosing(office, { keepsRefused: false, kept });
provideSlidePort(slidePort(office, { closing, watchWrites, pick: commands.pickPicture, errorText }));

const { offered: pdfExport, exporting: exportingPdf, run: exportPdf } = useDocumentPdf(office, (notes: boolean) => deckCommands.exportPdf(file.id, notes, office.locale.value));

/** Why the deck cannot be shown. */
const failed = ref<string | null>(null);
watch(failed, (why) => office.unreadable(why, locked.value));
watch(() => file.outside, () => (failed.value = null));
const menu = shallowRef<DocumentMenuRequest | null>(null);

/** A read-only deck takes no typing: the editor's own line says why, on a key that would write or a double-click on the slide. */
function onRefused(e: KeyboardEvent | MouseEvent) {
  const [edits, at] = [editor.value?.edits, e.target as HTMLElement];
  if (!edits?.locked.value || at.closest("input, textarea, select")) return;
  const writes = "key" in e ? !(e.metaKey || e.ctrlKey || e.altKey) && (/^\S$/u.test(e.key) || e.key === "Backspace" || e.key === "Delete") : !!at.closest("[data-testid='slides-main']");
  if (writes) edits.notify("office_locked_tip");
}

const pane = useTemplateRef<HTMLElement>("pane");
const focus = () => pane.value?.querySelector<HTMLElement>(".slide-deck-viewer")?.focus({ preventScroll: true });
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
    await nextTick();
    if (shown) focus();
  },
);
</script>

<template>
  <section ref="pane" class="office-pane" @keydown="onRefused" @dblclick="onRefused">
    <PasswordPane v-if="failed && locked" :office="office" :shown="shown" @unlocked="unlocked" />
    <p v-else-if="failed" class="pane-state" role="alert">{{ failed }}</p>
    <SlideEditor v-else ref="editor" class="office-pane-editor" :read-only="isReadOnly(file)" save-copy :pdf-export="pdfExport" :exporting-pdf="exportingPdf" @export-pdf="exportPdf($event.notes)" @upgrade-legacy="office.copyAsNewer()" @fallback="failed = $event" @request-context-menu="menu = $event" />
    <ContextMenu v-if="menu?.items?.length" :at="menu" :items="menu.items" :label="t('menu')" @close="menu = null" />
  </section>
</template>
