<script setup lang="ts">
/**
 * The bar above the slides: the toolbar with its tabs (`useSlideTools`) and, beside them, what is always shown
 * (notices, the state of the file, the slide's number). A press on it leaves the focus where it is, so typing on a
 * slide goes on; only its font and size boxes take the focus, and give it back.
 */
import { computed, toValue } from "vue";
import { HelpTip } from "../help-tip";
import { Icon } from "../icon";
import { OfficeToolTabs } from "../tool-tabs";
import { useSlidePort } from "./port";
import SlideExportPdf from "./SlideExportPdf.vue";
import type { SlideTextKey } from "./slideMessages";
import type { ZoomMode } from "./slideZoom";
import type { useSlideEdits } from "./useSlideEdits";
import type { useSlideFormat } from "./useSlideFormat";
import type { useSlidePdf } from "./useSlidePdf";
import type { useSlideTools } from "./useSlideTools";
import type { PptxSlideLayout } from "./types";

const props = defineProps<{
  tools: ReturnType<typeof useSlideTools>;
  edits: ReturnType<typeof useSlideEdits>;
  format: ReturnType<typeof useSlideFormat>;
  pdf: ReturnType<typeof useSlidePdf>;
  layout: PptxSlideLayout | null;
  current: number;
  zoom: ZoomMode;
  zoomPercent: number;
  exportingPdf?: boolean;
  saveCopy?: boolean;
  typing: boolean;
}>();
const emit = defineEmits<{ (e: "done"): void; (e: "zoomStep", dir: 1 | -1): void; (e: "fit"): void; (e: "upgradeLegacy"): void }>();
const { t, ZoomCluster, barEnd, toolbar } = useSlidePort<SlideTextKey>();

const setup = computed(() => toValue(toolbar));
const legacy = computed(() => props.edits.isPpt.value);
const indicator = computed(() => (props.layout?.slideCount ? t("slides_slide_of", { slide: props.current + 1, total: props.layout.slideCount }) : ""));
const noticeText = computed(() => {
  const n = props.edits.notice.value;
  return n ? t(n.text, n.params) : "";
});
const help = computed(() => (props.edits.editable.value ? `${t("slides_help")}\n${t("slides_help_typing")}\n${t("slides_help_placeholders")}` : t("slides_help")));

function onDown(e: MouseEvent) {
  if (!(e.target instanceof Element && e.target.closest("input, label"))) e.preventDefault();
}
/** The text typed on a slide goes on while the focus is in here (`useSlideTyping.onBlur`). */
function setRoot(el: unknown) {
  props.format.barEl.value = el instanceof HTMLElement ? el : null;
}
function fit() {
  emit("fit");
  emit("done");
}
function step(dir: 1 | -1) {
  emit("zoomStep", dir);
  emit("done");
}
</script>

<template>
  <div :ref="setRoot" class="sdv-tools" :class="{ typing }" data-testid="slides-toolbar" @mousedown="onDown">
    <OfficeToolTabs :tabs="tools.tabs.value" :end="tools.end.value" :setup="setup" :disabled="!edits.canEdit.value" @run="tools.run" @done="emit('done')">
      <template #status>
        <span v-if="edits.notice.value || edits.pptRefused.value" class="sdv-notice-room">
          <span v-if="edits.notice.value" class="sdv-notice" :class="{ warn: edits.notice.value.warn }" role="status" :title="noticeText" data-testid="slides-edit-notice">{{ noticeText }}</span>
          <span v-if="edits.pptRefused.value" class="sdv-notice warn" role="status" data-testid="slides-ppt-refused">
            {{ edits.pptRefusedText.value ?? t("slides_ppt_refused") }}
            <button v-if="saveCopy" type="button" class="sdv-textbtn" data-testid="slides-ppt-save-copy" @click="emit('upgradeLegacy')">{{ t("slides_ppt_save_copy") }}</button>
          </span>
        </span>
        <span v-if="layout?.slides[current]?.hidden" class="sdv-badge" data-testid="slides-hidden">{{ t("slides_hidden") }}</span>
        <span v-if="layout?.truncated" class="sdv-warn" :title="t('slides_truncated_tip')">
          <Icon icon="mdi:alert-outline" width="14" />
        </span>
        <span v-if="legacy" class="sdv-readonly" data-testid="slides-legacy-banner">
          <Icon icon="mdi:file-powerpoint-outline" width="14" />
          {{ t("slides_legacy_banner") }}
          <HelpTip :text="t('slides_legacy_tip')" testid="slides-legacy-help" side="bottom" />
        </span>
        <button v-if="legacy && !edits.locked.value && saveCopy" type="button" class="sdv-textbtn" data-testid="slides-legacy-upgrade" @click="emit('upgradeLegacy')">
          <Icon icon="mdi:lightning-bolt" width="14" />
          {{ t("slides_upgrade_to_pptx") }}
        </button>
        <span v-else-if="edits.locked.value && !barEnd" class="sdv-readonly" data-testid="slides-locked">
          <Icon icon="mdi:lock-outline" width="14" />
          {{ t("office_locked") }}
          <HelpTip :text="t('office_locked_tip')" testid="slides-locked-tip" side="bottom" />
        </span>
        <span v-else-if="edits.editable.value && !edits.locked.value && edits.readOnly.value" class="sdv-readonly" :title="t('canvas_edit_busy_tip')" data-testid="slides-readonly">
          <Icon icon="mdi:lock-outline" width="14" />
          {{ t("canvas_edit_readonly") }}
        </span>
        <HelpTip :text="help" testid="slides-help" side="bottom" />
      </template>
      <template #control-position>
        <span v-if="indicator" class="sdv-indicator" data-testid="slides-indicator">{{ indicator }}</span>
      </template>
      <template #control-zoom>
        <ZoomCluster prefix="slides" :percent="zoomPercent" :fit="zoom === 'fit'" :fit-label="t('slides_fit_width')" @step="step" @fit="fit" />
      </template>
      <template #control-pdf>
        <SlideExportPdf v-model:notes="pdf.notes.value" :exporting="exportingPdf" @export="pdf.run" />
      </template>
    </OfficeToolTabs>
  </div>
  <Teleport v-if="barEnd" :to="barEnd">
    <ZoomCluster prefix="slides" :percent="zoomPercent" :fit="zoom === 'fit'" :fit-label="t('slides_fit_width')" @step="(d: 1 | -1) => emit('zoomStep', d)" @fit="emit('fit')" />
  </Teleport>
</template>

<style scoped src="./SlideToolbar.css"></style>
