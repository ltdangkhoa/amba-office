<script setup lang="ts">
/**
 * The Word page view's side panel: page thumbnails (virtualised; a thumbnail is
 * painted from the decoded page, the panel asks for the pages it shows) and the document map
 * (headings, indented by level, the current section marked).
 */
import { computed, onMounted, ref, watch } from "vue";
import type { DisplayList } from "amba-office-render";
import type { DocxHeadingInfo, DocxPageLayout } from "./types";
import { useWordPort } from "./port";
import type { WordTextKey } from "./wordMessages";
import WordPageCanvas from "./WordPageCanvas.vue";

const props = defineProps<{
  layout: DocxPageLayout;
  lists: Map<number, DisplayList>;
  current: number;
  dpr: number;
  tab: "pages" | "outline";
}>();
const emit = defineEmits<{
  (e: "update:tab", tab: "pages" | "outline"): void;
  (e: "goPage", page: number): void;
  (e: "goHeading", heading: DocxHeadingInfo): void;
  (e: "visible", pages: number[]): void;
}>();
const { t } = useWordPort<WordTextKey>();

const THUMB_W = 112;
const LABEL_H = 26;
const scrollRef = ref<HTMLElement | null>(null);
const scrollTop = ref(0);
const viewH = ref(600);

const maxW = computed(() => Math.max(1, ...props.layout.pages.map((p) => p.width)));
const thumbScale = computed(() => THUMB_W / maxW.value);
const tops = computed(() => {
  const out: number[] = [];
  let y = 8;
  for (const p of props.layout.pages) {
    out.push(y);
    y += Math.round(p.height * thumbScale.value) + LABEL_H;
  }
  out.push(y);
  return out;
});
const shown = computed(() => {
  const top = scrollTop.value;
  const bottom = top + viewH.value;
  const out: number[] = [];
  for (let i = 0; i < props.layout.pageCount; i++) {
    if (tops.value[i + 1] >= top && tops.value[i] <= bottom) out.push(i);
  }
  return out;
});

function onScroll() {
  scrollTop.value = scrollRef.value?.scrollTop ?? 0;
  viewH.value = scrollRef.value?.clientHeight || 600;
}

watch(
  () => [props.tab, shown.value.join(",")] as const,
  () => {
    if (props.tab === "pages") emit("visible", shown.value);
  },
  { immediate: true },
);

// Keep the current page's thumbnail in view.
watch(
  () => props.current,
  (p) => {
    const el = scrollRef.value;
    if (!el || props.tab !== "pages") return;
    const y = tops.value[p] ?? 0;
    const h = el.clientHeight || 600;
    if (y < el.scrollTop || y + 80 > el.scrollTop + h) el.scrollTop = Math.max(0, y - h / 3);
  },
);

onMounted(onScroll);

const currentHeading = computed(() => {
  let found: number | null = null;
  props.layout.headings.forEach((h, i) => {
    if (h.page <= props.current) found = i;
  });
  return found;
});
</script>

<template>
  <div class="word-pages-sidebar" data-testid="word-pages-sidebar">
    <div class="wps-tabs" role="tablist">
      <button
        type="button"
        role="tab"
        class="wps-tab"
        :class="{ active: tab === 'pages' }"
        :aria-selected="tab === 'pages'"
        data-testid="word-pages-tab-thumbs"
        @click="emit('update:tab', 'pages')"
      >
        {{ t("word_pages_thumbnails") }}
      </button>
      <button
        type="button"
        role="tab"
        class="wps-tab"
        :class="{ active: tab === 'outline' }"
        :aria-selected="tab === 'outline'"
        data-testid="word-pages-tab-outline"
        @click="emit('update:tab', 'outline')"
      >
        {{ t("word_pages_outline") }}
      </button>
    </div>

    <div v-if="tab === 'pages'" ref="scrollRef" class="wps-scroll" @scroll="onScroll">
      <div class="wps-spacer" :style="{ height: `${tops[layout.pageCount]}px` }">
        <button
          v-for="p in shown"
          :key="p"
          type="button"
          class="wps-thumb"
          :class="{ current: p === current }"
          :style="{ top: `${tops[p]}px` }"
          :data-testid="`word-pages-thumb-${p}`"
          @click="emit('goPage', p)"
        >
          <WordPageCanvas
            :page="p"
            :list="lists.get(p) ?? null"
            :width-pt="layout.pages[p].width"
            :height-pt="layout.pages[p].height"
            :scale="thumbScale"
            :dpr="dpr"
            :marks="[]"
            thumb
          />
          <span class="wps-label">{{ layout.pages[p].label || p + 1 }}</span>
        </button>
      </div>
    </div>

    <div v-else class="wps-scroll wps-outline" data-testid="word-pages-outline">
      <p v-if="!layout.headings.length" class="wps-empty">{{ t("word_pages_no_headings") }}</p>
      <button
        v-for="(h, i) in layout.headings"
        :key="h.paragraph"
        type="button"
        class="wps-heading"
        :class="{ current: i === currentHeading }"
        :style="{ paddingInlineStart: `${8 + (Math.min(h.level, 6) - 1) * 12}px` }"
        :title="h.text"
        data-testid="word-pages-heading"
        @click="emit('goHeading', h)"
      >
        <span v-if="h.label" class="wps-heading-label">{{ h.label }}</span>
        <span class="ao:truncate">{{ h.text }}</span>
      </button>
    </div>
  </div>
</template>

<style scoped>
.word-pages-sidebar {
  width: 176px;
  flex: 0 0 auto;
  display: flex;
  flex-direction: column;
  min-height: 0;
  border-inline-end: 1px solid var(--ao-color-border);
  background: var(--ao-color-card);
}

.wps-tabs {
  display: flex;
  gap: 2px;
  padding: 6px;
  border-bottom: 1px solid var(--ao-color-border);
}

.wps-tab {
  flex: 1;
  font-size: 12px;
  padding: 3px 6px;
  border-radius: 6px;
  color: var(--ao-color-muted-foreground);
}

.wps-tab.active {
  background: var(--ao-color-muted);
  color: var(--ao-color-foreground);
  font-weight: 600;
}

.wps-scroll {
  flex: 1;
  min-height: 0;
  overflow: auto;
}

.wps-spacer {
  position: relative;
}

.wps-thumb {
  position: absolute;
  left: 50%;
  transform: translateX(-50%);
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 4px;
  padding: 2px;
  border-radius: 4px;
  outline: 2px solid transparent;
}

.wps-thumb.current {
  outline-color: var(--ao-color-primary);
}

.wps-label {
  font-size: 12px;
  color: var(--ao-color-muted-foreground);
}

.wps-outline {
  padding: 6px 4px;
}

.wps-empty {
  font-size: 12px;
  color: var(--ao-color-muted-foreground);
  padding: 8px;
}

.wps-heading {
  display: flex;
  gap: 6px;
  width: 100%;
  text-align: start;
  font-size: 12px;
  line-height: 1.35;
  padding-block: 4px;
  padding-inline-end: 6px;
  border-radius: 4px;
  color: var(--ao-color-foreground);
}

.wps-heading:hover {
  background: var(--ao-color-muted);
}

.wps-heading.current {
  color: var(--ao-color-primary);
  font-weight: 600;
}

.wps-heading-label {
  flex: 0 0 auto;
  color: var(--ao-color-muted-foreground);
}
</style>
