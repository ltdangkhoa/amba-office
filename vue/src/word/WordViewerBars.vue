<script setup lang="ts">
/**
 * The bars above the Word pages: the toolbar with its tabs (`useWordTools`), what is always shown beside them
 * (notices, edit state, page number), the host's activity bar and the find bar with its Replace row (not on a locked file).
 */
import { computed, nextTick, ref, toValue } from "vue";
import { Icon } from "../icon";
import { HelpTip } from "../help-tip";
import { OfficeToolTabs } from "../tool-tabs";
import { useWordPort } from "./port";
import type { WordTextKey } from "./wordMessages";
import type { DocxPageLayout } from "./types";
import type { useWordEditor } from "./useWordEditor";
import type { useWordReview } from "./useWordReview";
import type { useWordComments } from "./useWordComments";
import type { useWordFormat } from "./useWordFormat";
import type { useWordTable } from "./useWordTable";
import type { useWordPage } from "./useWordPage";
import type { useWordImage } from "./useWordImage";
import type { useWordNotes } from "./useWordNotes";
import type { useWordTyping } from "./useWordTyping";
import { useWordTools } from "./useWordTools";
import WordHeldBar from "./WordHeldBar.vue";
import WordPageSetupDialog from "./WordPageSetupDialog.vue";
import WordParagraphDialog from "./WordParagraphDialog.vue";
import WordTableSizeDialog from "./WordTableSizeDialog.vue";
import type { useWordFind } from "./useWordFind";
import type { useWordReplace } from "./useWordReplace";

const props = defineProps<{
  layout: DocxPageLayout | null;
  currentPage: number;
  sidebarOpen: boolean;
  zoom: "fit" | number;
  zoomPercent: number;
  markup: boolean;
  editor: ReturnType<typeof useWordEditor>;
  review: ReturnType<typeof useWordReview>;
  comments: ReturnType<typeof useWordComments>;
  fmt: ReturnType<typeof useWordFormat>;
  table: ReturnType<typeof useWordTable>;
  page: ReturnType<typeof useWordPage>;
  image: ReturnType<typeof useWordImage>;
  notes: ReturnType<typeof useWordNotes>;
  typing: ReturnType<typeof useWordTyping>;
  typingOn: boolean;
  find: ReturnType<typeof useWordFind>;
  replace: ReturnType<typeof useWordReplace>;
  pdfExport?: boolean;
  exportingPdf?: boolean;
}>();

const emit = defineEmits<{
  (e: "toggleSidebar"): void;
  (e: "openFind"): void;
  (e: "closeFind"): void;
  (e: "zoomStep", dir: 1 | -1): void;
  (e: "fit"): void;
  (e: "formatDone"): void;
  (e: "exportPdf"): void;
}>();

/** `barTarget`: the preview header's slot, page number and zoom move there; absent, they stay in this bar. */
const { t, ZoomCluster, barEnd: barTarget, toolbar } = useWordPort<WordTextKey>();
const inHeader = computed(() => !!barTarget?.value);
/** What is typed while another writer has the file waits for it, or no more is taken. */
const writer = computed(() => {
  const state = props.editor.held?.value?.writer.value;
  return state && { state, text: t(state === "waiting" ? "word_agent_waiting" : "word_agent_paused") };
});

/** Which command is in which tab, and what each one does. */
const tools = useWordTools({
  ...props,
  typingOn: () => props.typingOn,
  t,
  sidebarOpen: () => props.sidebarOpen,
  toggleSidebar: () => emit("toggleSidebar"),
  openFind: () => emit("openFind"),
  zoomElsewhere: () => inHeader.value,
  pdf: () => (props.pdfExport ? { exporting: !!props.exportingPdf } : null),
  exportPdf: () => emit("exportPdf"),
});
const setup = computed(() => toValue(toolbar));
function setMarkup(all: boolean) {
  props.review.setMarkup(all);
  emit("formatDone");
}

const noticeText = computed(() => {
  const n = props.editor.notice.value;
  return n ? t(n.text, n.params) : "";
});
const pageIndicator = computed(() => {
  const n = props.layout?.pageCount ?? 0;
  return n ? t("word_pages_page_of", { page: props.currentPage + 1, total: n }) : "";
});
const findCount = computed(() => (props.find.hits.value.length ? t("canvas_find_count", { n: props.find.index.value + 1, total: props.find.hits.value.length }) : t("canvas_find_none")));

const findInput = ref<HTMLInputElement | null>(null);
const replaceKeys = /mac/i.test(typeof navigator === "undefined" ? "" : navigator.platform || navigator.userAgent || "") ? "⌘⇧H" : "Ctrl+H";
/** Focuses and selects the find field once the bar is shown. */
async function focusFind() {
  await nextTick();
  findInput.value?.focus();
  findInput.value?.select();
}

function onFindKeydown(e: KeyboardEvent) {
  if (e.key === "Enter") {
    e.preventDefault();
    if (e.shiftKey) props.find.prev();
    else props.find.next();
  } else if (e.key === "Escape") {
    e.preventDefault();
    e.stopPropagation();
    emit("closeFind");
  }
}

const replaceInput = ref<HTMLInputElement | null>(null);
/** Shows the Replace row and focuses its field (⌘⇧H / Ctrl+H, or the chevron). */
async function focusReplace() {
  if (!props.replace.usable()) return focusFind();
  props.replace.open.value = true;
  await nextTick();
  replaceInput.value?.focus();
  replaceInput.value?.select();
}

function onReplaceKeydown(e: KeyboardEvent) {
  if (e.key === "Enter") {
    e.preventDefault();
    void props.replace.one();
  } else if (e.key === "Escape") {
    e.preventDefault();
    e.stopPropagation();
    emit("closeFind");
  }
}

defineExpose({ focusFind, focusReplace });
</script>

<template>
  <OfficeToolTabs :tabs="tools.tabs.value" :end="tools.end.value" :help="editor.editable.value && !editor.locked.value ? t('word_edit_tip') : undefined" :setup="setup" :disabled="fmt.disabled.value" :testid="fmt.visible.value ? undefined : 'word-view-bar'" @run="tools.run" @done="emit('formatDone')">
    <template #status>
      <span v-if="editor.notice.value || writer" class="wpv-notice-room">
        <span v-if="editor.notice.value" class="wpv-notice" :class="{ warn: editor.notice.value.warn }" role="status" data-testid="word-edit-notice" :title="noticeText"><span class="wpv-notice-text">{{ noticeText }}</span> <HelpTip v-if="editor.notice.value.tip" :text="t(editor.notice.value.tip)" testid="word-edit-notice-tip" side="bottom" /></span>
        <span v-if="writer" class="wpv-notice wpv-writer" role="status" :title="writer.text" data-testid="word-agent-wait" :data-state="writer.state"><span class="wpv-notice-text">{{ writer.text }}</span></span>
      </span>
      <span v-if="layout?.truncated" class="wpv-warn" :title="t('word_pages_truncated_tip')">
        <Icon icon="mdi:alert-outline" width="14" />
      </span>
      <span v-if="editor.locked.value && !inHeader" class="wpv-edit" data-testid="word-locked">
        <Icon icon="mdi:lock-outline" width="14" />
        <span>{{ t("office_locked") }}</span>
        <HelpTip :text="t('office_locked_tip')" testid="word-locked-tip" side="bottom" />
      </span>
      <span v-else-if="editor.editable.value && !editor.locked.value && !writer" class="wpv-edit" :title="editor.readOnly.value ? t('canvas_edit_busy_tip') : t('word_edit_tip')" data-testid="word-edit-state">
        <Icon :icon="editor.readOnly.value ? 'mdi:lock-outline' : 'mdi:pencil-outline'" width="14" />
        <span v-if="editor.readOnly.value">{{ t("canvas_edit_readonly") }}</span>
      </span>
      <span v-if="pageIndicator && !inHeader" class="wpv-indicator" data-testid="word-pages-indicator" :title="layout?.pages[currentPage]?.label">{{ pageIndicator }}</span>
    </template>
    <template #control-markup>
      <span class="wpv-seg" role="group" :aria-label="t('word_review_markup')" :title="t('word_review_markup_tip')" data-testid="word-review-markup" @mousedown.prevent>
        <button type="button" :class="{ active: markup }" :aria-pressed="markup" data-testid="word-review-markup-all" @click="setMarkup(true)">{{ t("word_review_markup_all") }}</button>
        <button type="button" :class="{ active: !markup }" :aria-pressed="!markup" data-testid="word-review-markup-final" @click="setMarkup(false)">{{ t("word_review_markup_final") }}</button>
      </span>
    </template>
    <template #control-zoom>
      <ZoomCluster prefix="word-pages" :percent="zoomPercent" :fit="zoom === 'fit'" :fit-label="t('word_pages_fit_width')" @step="(d: 1 | -1) => emit('zoomStep', d)" @fit="emit('fit')" />
    </template>
  </OfficeToolTabs>
  <Teleport v-if="barTarget" :to="barTarget">
    <div class="ao:flex ao:items-center ao:gap-1" data-testid="word-bar-cluster">
      <ZoomCluster prefix="word-pages" :percent="zoomPercent" :fit="zoom === 'fit'" :fit-label="t('word_pages_fit_width')" @step="(d: 1 | -1) => emit('zoomStep', d)" @fit="emit('fit')">
        <span v-if="pageIndicator" class="ao:inline-flex ao:h-7 ao:items-center ao:px-2 ao:text-xs ao:tabular-nums ao:select-none" data-testid="word-pages-indicator" :title="layout?.pages[currentPage]?.label">{{ pageIndicator }}</span>
      </ZoomCluster>
    </div>
  </Teleport>

  <WordHeldBar :editor="editor" />
  <WordPageSetupDialog :page="page" />
  <WordParagraphDialog :fmt="fmt" />
  <WordTableSizeDialog :table="table" />
  <div v-if="find.open.value" class="wpv-findbar" data-testid="word-pages-findbar">
    <button
      v-if="replace.usable()"
      type="button"
      class="wpv-btn"
      :class="{ active: replace.open.value }"
      :title="`${t('word_replace_toggle')} (${replaceKeys})`"
      :aria-label="t('word_replace_toggle')"
      :aria-expanded="replace.open.value"
      data-testid="word-pages-replace-toggle"
      @click="replace.open.value ? (replace.open.value = false) : focusReplace()"
    >
      <Icon :icon="replace.open.value ? 'mdi:chevron-down' : 'mdi:chevron-right'" width="16" />
    </button>
    <Icon v-else icon="mdi:magnify" width="14" class="ao:text-muted-foreground" />
    <input
      ref="findInput"
      v-model="find.query.value"
      class="wpv-find-input"
      :placeholder="t('word_pages_find_placeholder')"
      data-testid="word-pages-find-input"
      @keydown="onFindKeydown"
    />
    <span v-if="find.query.value.trim()" class="wpv-find-count" data-testid="word-pages-find-count">{{ findCount }}</span>
    <button type="button" class="wpv-btn" :class="{ active: find.matchCase.value }" :title="t('word_find_match_case')" :aria-label="t('word_find_match_case')" :aria-pressed="find.matchCase.value" data-testid="word-pages-find-case" @click="find.matchCase.value = !find.matchCase.value"><Icon icon="mdi:format-letter-case" width="16" /></button>
    <button type="button" class="wpv-btn" :class="{ active: find.wholeWord.value }" :title="t('word_find_whole_word')" :aria-label="t('word_find_whole_word')" :aria-pressed="find.wholeWord.value" data-testid="word-pages-find-word" @click="find.wholeWord.value = !find.wholeWord.value">
      <Icon icon="mdi:format-letter-matches" width="16" />
    </button>
    <button type="button" class="wpv-btn" :title="t('canvas_find_prev')" :aria-label="t('canvas_find_prev')" data-testid="word-pages-find-prev" @click="find.prev()">
      <Icon icon="mdi:chevron-up" width="16" />
    </button>
    <button type="button" class="wpv-btn" :title="t('canvas_find_next')" :aria-label="t('canvas_find_next')" data-testid="word-pages-find-next" @click="find.next()">
      <Icon icon="mdi:chevron-down" width="16" />
    </button>
    <button type="button" class="wpv-btn" :title="t('close')" :aria-label="t('close')" data-testid="word-pages-find-close" @click="emit('closeFind')">
      <Icon icon="mdi:close" width="14" />
    </button>
    <div v-if="replace.open.value && replace.usable()" class="wpv-find-row" data-testid="word-pages-replace-row">
      <input
        ref="replaceInput"
        v-model="replace.text.value"
        class="wpv-find-input"
        :placeholder="t('word_replace_placeholder')"
        data-testid="word-pages-replace-input"
        @keydown="onReplaceKeydown"
      />
      <button type="button" class="wpv-textbtn" :disabled="!find.hits.value.length || replace.busy.value" data-testid="word-pages-replace-one" @click="replace.one()">{{ t("word_replace_one") }}</button>
      <button type="button" class="wpv-textbtn" :disabled="!find.hits.value.length || replace.busy.value" data-testid="word-pages-replace-all" @click="replace.all()">{{ t("word_replace_all") }}</button>
    </div>
  </div>
</template>

<style scoped src="./WordViewerBars.css"></style>
