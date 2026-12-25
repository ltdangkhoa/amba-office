<script setup lang="ts">
/**
 * The review pane of the Word page view: the document's tracked changes (author,
 * date, kind, a short text), Previous/Next, Accept/Reject of the current change or of the
 * changes the selection touches, and Accept all / Reject all. A click on a change scrolls to
 * it and selects it on the page.
 */
import { computed, nextTick, ref, watch } from "vue";
import { Icon } from "../icon";
import { HelpTip } from "../help-tip";
import { useWordPort } from "./port";
import type { WordTextKey } from "./wordMessages";
import { revisionColor, type ReviewItem, type ReviewKind } from "./reviewItems";

const props = defineProps<{
  items: ReviewItem[];
  current: number;
  /** Changes the selection touches (highlighted). */
  selected: ReviewItem[];
  /** What Accept / Reject act on: the selection's changes, else the current one. */
  targets: ReviewItem[];
  /** The user may write the file now. */
  canReview: boolean;
}>();

const emit = defineEmits<{
  (e: "select", index: number): void;
  (e: "prev"): void;
  (e: "next"): void;
  (e: "accept", which: ReviewItem[] | "all"): void;
  (e: "reject", which: ReviewItem[] | "all"): void;
  (e: "close"): void;
}>();

const { t } = useWordPort<WordTextKey>();
const listRef = ref<HTMLElement | null>(null);

const KIND: Record<ReviewKind, WordTextKey> = {
  insert: "word_review_kind_insert",
  delete: "word_review_kind_delete",
  moveFrom: "word_review_kind_move_from",
  moveTo: "word_review_kind_move_to",
  format: "word_review_kind_format",
  rowInsert: "word_review_kind_row_insert",
  rowDelete: "word_review_kind_row_delete",
  paragraphInsert: "word_review_kind_paragraph_insert",
  paragraphDelete: "word_review_kind_paragraph_delete",
};

function when(date: string | null): string {
  if (!date) return "";
  const d = new Date(date);
  if (Number.isNaN(d.getTime())) return "";
  try {
    return new Intl.DateTimeFormat(undefined, { dateStyle: "short", timeStyle: "short" }).format(d);
  } catch {
    return d.toISOString().slice(0, 16).replace("T", " ");
  }
}

const position = computed(() => (props.items.length ? t("word_review_position", { n: String(Math.max(0, props.current) + 1), total: String(props.items.length) }) : ""));

watch(
  () => props.current,
  async (i) => {
    await nextTick();
    listRef.value?.querySelector<HTMLElement>(`[data-index="${i}"]`)?.scrollIntoView?.({ block: "nearest" });
  },
);
</script>

<template>
  <aside class="wrp" data-testid="word-review-pane" :aria-label="t('word_review_title')">
    <header class="wrp-head">
      <span class="wrp-title">{{ t("word_review_title") }}</span>
      <HelpTip :text="t('word_review_tip')" testid="word-review-help" side="bottom" />
      <span class="ao:grow" />
      <span v-if="position" class="wrp-pos" data-testid="word-review-position">{{ position }}</span>
      <button type="button" class="wrp-btn" :title="t('word_review_prev')" :aria-label="t('word_review_prev')" :disabled="!items.length" data-testid="word-review-prev" @click="emit('prev')">
        <Icon icon="mdi:chevron-up" width="16" />
      </button>
      <button type="button" class="wrp-btn" :title="t('word_review_next')" :aria-label="t('word_review_next')" :disabled="!items.length" data-testid="word-review-next" @click="emit('next')">
        <Icon icon="mdi:chevron-down" width="16" />
      </button>
      <button type="button" class="wrp-btn" :title="t('close')" :aria-label="t('close')" data-testid="word-review-close" @click="emit('close')">
        <Icon icon="mdi:close" width="14" />
      </button>
    </header>

    <div v-if="canReview && items.length" class="wrp-actions">
      <button type="button" class="wrp-act" :disabled="!targets.length" data-testid="word-review-accept" @click="emit('accept', targets)">
        <Icon icon="mdi:check" width="14" />{{ t("word_review_accept") }}
      </button>
      <button type="button" class="wrp-act" :disabled="!targets.length" data-testid="word-review-reject" @click="emit('reject', targets)">
        <Icon icon="mdi:close" width="14" />{{ t("word_review_reject") }}
      </button>
      <span class="ao:grow" />
      <button type="button" class="wrp-act" data-testid="word-review-accept-all" @click="emit('accept', 'all')">{{ t("word_review_accept_all") }}</button>
      <button type="button" class="wrp-act" data-testid="word-review-reject-all" @click="emit('reject', 'all')">{{ t("word_review_reject_all") }}</button>
    </div>

    <p v-if="!items.length" class="wrp-empty" data-testid="word-review-empty">{{ t("word_review_none") }}</p>
    <ol v-else ref="listRef" class="wrp-list">
      <li
        v-for="(it, i) in items"
        :key="it.ids.join(',')"
        class="wrp-item"
        :class="{ current: i === current, selected: selected.includes(it) }"
        :data-index="i"
        data-testid="word-review-item"
        role="button"
        tabindex="0"
        @click="emit('select', i)"
        @keydown.enter.prevent="emit('select', i)"
      >
        <div class="wrp-meta">
          <span class="wrp-dot" :style="{ background: revisionColor(it.color) }" />
          <span class="wrp-author">{{ it.author || t("word_review_unknown_author") }}</span>
          <span class="wrp-date">{{ when(it.date) }}</span>
        </div>
        <div class="wrp-kind" :style="{ color: revisionColor(it.color) }">{{ t(KIND[it.kind]) }}</div>
        <div v-if="it.text" class="wrp-text" :class="{ del: it.kind === 'delete' || it.kind === 'moveFrom' || it.kind === 'rowDelete' }">{{ it.text }}</div>
        <div v-if="canReview" class="wrp-row-acts">
          <button type="button" class="wrp-btn" :title="t('word_review_accept')" :aria-label="t('word_review_accept')" data-testid="word-review-item-accept" @click.stop="emit('accept', [it])">
            <Icon icon="mdi:check" width="14" />
          </button>
          <button type="button" class="wrp-btn" :title="t('word_review_reject')" :aria-label="t('word_review_reject')" data-testid="word-review-item-reject" @click.stop="emit('reject', [it])">
            <Icon icon="mdi:close" width="14" />
          </button>
        </div>
      </li>
    </ol>
  </aside>
</template>

<style scoped>
.wrp {
  width: 280px;
  flex: 0 0 280px;
  display: flex;
  flex-direction: column;
  min-height: 0;
  background: var(--ao-color-card);
  border-left: 1px solid var(--ao-color-border);
  font-size: 12px;
}

.wrp-head,
.wrp-actions {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 4px 8px;
  border-bottom: 1px solid var(--ao-color-border);
}

.wrp-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  border-radius: 6px;
  color: var(--ao-color-muted-foreground);
}

.wrp-btn:hover:not(:disabled) {
  color: var(--ao-color-foreground);
  background: var(--ao-color-muted);
}

.wrp-btn:disabled {
  opacity: 0.5;
}

.wrp-title {
  font-weight: 600;
}

.wrp-pos {
  color: var(--ao-color-muted-foreground);
  font-variant-numeric: tabular-nums;
}

.wrp-act {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 2px 6px;
  border-radius: 6px;
  border: 1px solid var(--ao-color-border);
  color: var(--ao-color-foreground);
}

.wrp-act:hover:not(:disabled) {
  background: var(--ao-color-muted);
}

.wrp-act:disabled {
  opacity: 0.5;
}

.wrp-empty {
  padding: 12px;
  color: var(--ao-color-muted-foreground);
}

.wrp-list {
  list-style: none;
  margin: 0;
  padding: 4px;
  overflow-y: auto;
  flex: 1 1 auto;
}

.wrp-item {
  position: relative;
  padding: 6px 8px;
  border-radius: 6px;
  cursor: pointer;
  border: 1px solid transparent;
}

.wrp-item:hover {
  background: var(--ao-color-muted);
}

.wrp-item.current {
  border-color: var(--ao-color-border);
  background: var(--ao-color-muted);
}

.wrp-item.selected {
  border-color: var(--ao-color-primary);
}

.wrp-item:hover .wrp-row-acts, .wrp-item.current .wrp-row-acts {
  visibility: visible;
}

.wrp-meta {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.wrp-dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  flex: 0 0 auto;
}

.wrp-author {
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.wrp-date {
  color: var(--ao-color-muted-foreground);
  white-space: nowrap;
}

.wrp-kind {
  margin-top: 2px;
}

.wrp-text {
  margin-top: 2px;
  color: var(--ao-color-foreground);
  overflow-wrap: anywhere;
}

.wrp-text.del {
  text-decoration: line-through;
}

.wrp-row-acts {
  position: absolute;
  top: 2px;
  right: 2px;
  display: flex;
  visibility: hidden;
  background: var(--ao-color-card);
  border-radius: 6px;
}

.wrp-row-acts .wrp-btn {
  width: 24px;
  height: 24px;
}
</style>
