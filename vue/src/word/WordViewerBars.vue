<script setup lang="ts">
/**
 * The bars above the Word pages (split out of WordPagesViewer): the toolbar (sidebar toggle, page
 * indicator, edit state, review markup, find, zoom), the shared office format bar,
 * the host's activity bar and the find bar with its Replace row (not on a locked file).
 */
import { computed, nextTick, ref } from "vue";
import { Icon } from "../icon";
import { modKey, OfficeFormatBar } from "../format-bar";
import { HelpTip } from "../help-tip";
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
  find: ReturnType<typeof useWordFind>;
  replace: ReturnType<typeof useWordReplace>;
}>();

const emit = defineEmits<{
  (e: "toggleSidebar"): void;
  (e: "openFind"): void;
  (e: "closeFind"): void;
  (e: "zoomStep", dir: 1 | -1): void;
  (e: "fit"): void;
  (e: "formatDone"): void;
}>();

/** `barTarget`: the preview header's slot, page number and zoom move there; absent, they stay in this bar. */
const { t, ZoomCluster, barEnd: barTarget } = useWordPort<WordTextKey>();
const inHeader = computed(() => !!barTarget?.value);
/** What is typed while another writer has the file waits for it, or no more is taken. */
const writer = computed(() => {
  const state = props.editor.held?.value?.writer.value;
  return state && { state, text: t(state === "waiting" ? "word_agent_waiting" : "word_agent_paused") };
});

/** The format bar's controls with the table menu, cell shading and page break. */
const controls = computed(() => [...props.fmt.controls.value, ...props.table.controls.value, ...props.image.controls.value, ...props.page.controls.value]);
const TABLE_IDS = new Set(["table", "tableShade", "pageBreak", "insertTable"]);
const PAGE_IDS = new Set(["pageSetup", "updateToc", "insertToc", "headerFooter", "titlePage", "pageNumber"]);
function onRun(id: string, value?: string) {
  if (props.image.run(id)) return;
  if (PAGE_IDS.has(id)) void props.page.run(id, value);
  else if (TABLE_IDS.has(id)) void props.table.run(id, value);
  else void props.fmt.run(id, value);
}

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
  <div class="wpv-toolbar">
    <button
      type="button"
      class="wpv-btn"
      :class="{ active: sidebarOpen }"
      :title="t('word_pages_sidebar')"
      :aria-label="t('word_pages_sidebar')"
      :aria-pressed="sidebarOpen"
      data-testid="word-pages-sidebar-toggle"
      @click="emit('toggleSidebar')"
    >
      <Icon icon="mdi:page-layout-sidebar-left" width="16" />
    </button>
    <span v-if="pageIndicator && !inHeader" class="wpv-indicator" data-testid="word-pages-indicator" :title="layout?.pages[currentPage]?.label">{{ pageIndicator }}</span>
    <span v-if="layout?.truncated" class="wpv-warn" :title="t('word_pages_truncated_tip')">
      <Icon icon="mdi:alert-outline" width="14" />
    </span>
    <span class="ao:grow" />
    <span v-if="editor.notice.value" class="wpv-notice" :class="{ warn: editor.notice.value.warn }" role="status" data-testid="word-edit-notice">{{ t(editor.notice.value.text, editor.notice.value.params) }} <HelpTip v-if="editor.notice.value.tip" :text="t(editor.notice.value.tip)" testid="word-edit-notice-tip" side="bottom" /></span>
    <span v-if="writer" class="wpv-notice wpv-writer" role="status" :title="writer.text" data-testid="word-agent-wait" :data-state="writer.state">{{ writer.text }}</span>
    <span v-if="editor.locked.value && !inHeader" class="wpv-edit" data-testid="word-locked">
      <Icon icon="mdi:lock-outline" width="14" />
      <span>{{ t("office_locked") }}</span>
      <HelpTip :text="t('office_locked_tip')" testid="word-locked-tip" side="bottom" />
    </span>
    <span v-else-if="editor.editable.value && !editor.locked.value && !writer" class="wpv-edit" :title="editor.readOnly.value ? t('canvas_edit_busy_tip') : t('word_edit_tip')" data-testid="word-edit-state">
      <Icon :icon="editor.readOnly.value ? 'mdi:lock-outline' : 'mdi:pencil-outline'" width="14" />
      <span v-if="editor.readOnly.value">{{ t("canvas_edit_readonly") }}</span>
    </span>
    <template v-if="review.hasChanges.value || review.paneOpen.value">
      <span class="wpv-seg" role="group" :title="t('word_review_markup_tip')" data-testid="word-review-markup">
        <button type="button" :class="{ active: markup }" :aria-pressed="markup" data-testid="word-review-markup-all" @click="review.setMarkup(true)">{{ t("word_review_markup_all") }}</button>
        <button type="button" :class="{ active: !markup }" :aria-pressed="!markup" data-testid="word-review-markup-final" @click="review.setMarkup(false)">{{ t("word_review_markup_final") }}</button>
      </span>
      <button type="button" class="wpv-btn" :class="{ active: review.paneOpen.value }" :title="t('word_review_open')" :aria-label="t('word_review_open')" :aria-pressed="review.paneOpen.value" data-testid="word-review-toggle" @click="review.paneOpen.value = !review.paneOpen.value">
        <Icon icon="mdi:file-document-edit-outline" width="16" />
      </button>
    </template>
    <button
      v-if="comments.threads.value.length"
      type="button"
      class="wpv-btn"
      :class="{ active: comments.shown.value }"
      :title="t('wcm_tip')"
      :aria-label="t('wcm_toggle')"
      :aria-pressed="comments.shown.value"
      data-testid="word-comments-toggle"
      @click="comments.toggle()"
    >
      <Icon icon="mdi:comment-text-multiple-outline" width="16" />
    </button>
    <button type="button" class="wpv-btn" :title="`${t('canvas_menu_find')} (${modKey()}F)`" :aria-label="t('canvas_menu_find')" data-testid="word-pages-find-open" @click="emit('openFind')">
      <Icon icon="mdi:magnify" width="16" />
    </button>
    <template v-if="!inHeader">
      <span class="wpv-sep" />
      <ZoomCluster prefix="word-pages" :percent="zoomPercent" :fit="zoom === 'fit'" :fit-label="t('word_pages_fit_width')" @step="(d: 1 | -1) => emit('zoomStep', d)" @fit="emit('fit')" />
    </template>
  </div>
  <Teleport v-if="barTarget" :to="barTarget">
    <div class="ao:flex ao:items-center ao:gap-1" data-testid="word-bar-cluster">
      <ZoomCluster prefix="word-pages" :percent="zoomPercent" :fit="zoom === 'fit'" :fit-label="t('word_pages_fit_width')" @step="(d: 1 | -1) => emit('zoomStep', d)" @fit="emit('fit')">
        <span v-if="pageIndicator" class="ao:inline-flex ao:h-7 ao:items-center ao:px-2 ao:text-xs ao:tabular-nums ao:select-none" data-testid="word-pages-indicator" :title="layout?.pages[currentPage]?.label">{{ pageIndicator }}</span>
      </ZoomCluster>
    </div>
  </Teleport>

  <OfficeFormatBar v-if="fmt.visible.value" fit :controls="controls" :disabled="fmt.disabled.value" :help="`${t('wfmt_help')} ${t('wlist_tip')} ${t('wtbl_tip')} ${t('wimg_tip')}`" @run="onRun" @done="emit('formatDone')" />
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
