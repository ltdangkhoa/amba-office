<script setup lang="ts">
/**
 * The office format bar: one toolbar for sheets, Word pages and slides. It draws the adapter's
 * `controls` (see `formatBar.ts`) and reports `run(id, value)`; the adapter applies it through
 * its host command. Below `narrowAt` px the `secondary` controls move into a "more" menu.
 * Recent colours are shared by every colour control.
 *
 * The `fb-*` and `office-format-bar` classes are stable hooks for hosts and tests; the look
 * comes from the `ao:` utilities.
 */
import { computed, nextTick, onBeforeUnmount, onMounted, onUpdated, ref } from "vue";
import { Icon } from "../icon";
import { HelpTip } from "../help-tip";
import { useOfficeI18n } from "../i18n";
import { cn } from "../lib/cn";
import { clipOf } from "./clip";
import { fitControls, foldControls, loadRecent, pushRecent, saveRecent, splitControls, type FormatControl } from "./formatBar";
import FormatBarControl from "./FormatBarControl.vue";

const props = withDefaults(
  defineProps<{
    controls: FormatControl[];
    disabled?: boolean;
    /** Accessible name of the toolbar; defaults to "Format" in the active locale. */
    label?: string;
    /** Name of the "more" button; defaults to "More formatting" in the active locale. */
    moreLabel?: string;
    /** Text of the [?] tip at the end of the bar. */
    help?: string;
    narrowAt?: number;
    /**
     * One row, whatever the width: the controls that do not fit (measured, the right end first)
     * go into the "more" menu, and `secondary` / `narrowAt` are not used (the sheet bar).
     */
    fit?: boolean;
    /** The "more" menu is a list that says what each control does; popups open inside it. */
    named?: boolean;
    testid?: string;
  }>(),
  { disabled: false, label: undefined, moreLabel: undefined, help: "", narrowAt: 820, fit: false, named: false, testid: "office-format-bar" },
);
const emit = defineEmits<{ (e: "run", id: string, value?: string): void; (e: "done"): void }>();
const { t } = useOfficeI18n();
const barLabel = computed(() => props.label ?? t("format_bar_label"));
const moreText = computed(() => props.moreLabel ?? t("format_bar_more"));

const root = ref<HTMLElement | null>(null);
const width = ref(Number.POSITIVE_INFINITY);
const moreOpen = ref(false);
const recent = ref<string[]>(loadRecent());
let observer: ResizeObserver | null = null;

/** Measured widths of the inline controls by id (kept for those moved into the menu). */
const widths = ref<Record<string, number>>({});
const items = ref<HTMLElement | null>(null);
const split = computed(() => {
  if (!props.fit) return splitControls(props.controls, width.value < props.narrowAt);
  const fit = props.controls.some((c) => c.kind !== "separator" && c.fold !== undefined) ? foldControls : fitControls;
  return fit(props.controls, widths.value, width.value - (props.help ? 28 : 0));
});

/** Reads the width of every inline control once it is drawn. */
function measure() {
  const el = items.value;
  if (!props.fit || !el) return;
  const next = { ...widths.value };
  let changed = false;
  split.value.inline.forEach((c, i) => {
    const node = el.children[i] as HTMLElement | undefined;
    const w = node && c.kind !== "separator" ? Math.ceil(node.getBoundingClientRect().width) : 0;
    if (w > 0 && next[c.id] !== w) {
      next[c.id] = w;
      changed = true;
    }
  });
  if (changed) widths.value = next;
}
onUpdated(() => void nextTick(measure));

onMounted(() => {
  if (typeof ResizeObserver === "undefined" || !root.value) return;
  observer = new ResizeObserver((entries) => {
    const w = entries[0]?.contentRect.width;
    if (w) width.value = w;
  });
  observer.observe(root.value);
  void nextTick(measure);
});
onBeforeUnmount(() => observer?.disconnect());

/** Closes the "more" menu on a press outside it (the grid, the rest of the bar). */
const more = ref<HTMLElement | null>(null);
function onOutside(e: PointerEvent) {
  if (more.value && !more.value.contains(e.target as Node)) setMore(false);
}
function onMoreKey(e: KeyboardEvent) {
  // A popup open in the list closes first.
  if (e.key === "Escape" && !morePop.value?.querySelector(".fb-pop")) setMore(false);
}
function setMore(open: boolean) {
  moreOpen.value = open;
  if (open && props.named) void nextTick(placeMore);
  const listen = open ? "addEventListener" : "removeEventListener";
  document[listen]("pointerdown", onOutside as EventListener, true);
  if (props.named) document[listen]("keydown", onMoreKey as EventListener, true);
}
onBeforeUnmount(() => setMore(false));

const morePop = ref<HTMLElement | null>(null);
/** The list ends inside the window; what is longer scrolls. */
const moreHeight = ref<string | undefined>();
function placeMore() {
  const el = morePop.value;
  const room = el ? clipOf(el).bottom - el.getBoundingClientRect().top - 4 : 0;
  moreHeight.value = room > 100 ? `${room}px` : undefined;
}

function onRun(id: string, value?: string) {
  const c = props.controls.find((x) => x.id === id);
  if (c?.kind === "color" && value) {
    recent.value = pushRecent(recent.value, value);
    saveRecent(recent.value);
  }
  // A control with a double-click (the format painter's lock) keeps the menu open after its
  // first click, so the second click and the dblclick reach the same button; a press outside
  // the menu (picking the cells to paint) closes it.
  const dbl = !!c && "dblValue" in c && c.dblValue !== undefined;
  if (!dbl) setMore(false);
  emit("run", id, value);
  emit("done");
}

const barClass = "office-format-bar ao:relative ao:z-[4] ao:flex ao:items-center ao:gap-[1px] ao:min-w-0 ao:px-[6px] ao:py-[2px] ao:border-b ao:border-border ao:bg-card";
const itemsClass = computed(() => cn("fb-items ao:flex ao:items-center ao:gap-[1px] ao:min-w-0", props.fit && "fit ao:flex-[1_1_0] ao:flex-nowrap"));
const moreBtnClass = computed(() =>
  cn(
    "fb-more-btn ao:inline-flex ao:items-center ao:justify-center ao:w-[26px] ao:h-[26px] ao:rounded-[4px] ao:text-foreground ao:hover:bg-muted",
    moreOpen.value && "on ao:bg-muted",
  ),
);
const morePopClass = computed(() => `${props.named ? "named ao:block ao:w-[264px] ao:overflow-y-auto" : "ao:flex ao:flex-wrap ao:items-center ao:gap-[1px] ao:w-max ao:max-w-[280px]"} ${MORE_POP}`);
const MORE_POP =
  "fb-more-pop ao:absolute ao:top-[calc(100%+4px)] ao:right-0 ao:z-30 ao:p-[4px] ao:rounded-[8px] ao:border ao:border-border ao:bg-popover ao:shadow-[0_8px_24px_rgb(0_0_0/0.18)]";
</script>

<template>
  <div ref="root" :class="barClass" role="toolbar" :aria-label="barLabel" :aria-disabled="disabled" :data-testid="testid">
    <div ref="items" :class="itemsClass">
      <FormatBarControl v-for="c in split.inline" :key="c.id" :control="c" :disabled="disabled" :recent="recent" @run="onRun" @done="emit('done')">
        <template v-for="(_, name) in $slots" #[name]="sp"><slot :name="name" v-bind="sp" /></template>
      </FormatBarControl>
    </div>
    <span v-if="split.more.length" ref="more" class="fb-more ao:relative ao:inline-flex ao:shrink-0">
      <button type="button" :class="moreBtnClass" :title="moreText" :aria-label="moreText" :aria-expanded="moreOpen" data-testid="fb-more" @mousedown.prevent @click="setMore(!moreOpen)">
        <Icon icon="mdi:dots-horizontal" width="16" />
      </button>
      <div v-if="moreOpen" ref="morePop" :class="morePopClass" :style="{ maxHeight: named ? moreHeight : undefined }" data-testid="fb-more-pop">
        <FormatBarControl v-for="c in split.more" :key="c.id" :control="c" :named="named" :disabled="disabled" :recent="recent" @run="onRun" @done="emit('done')">
          <template v-for="(_, name) in $slots" #[name]="sp"><slot :name="name" v-bind="sp" /></template>
        </FormatBarControl>
      </div>
    </span>
    <HelpTip v-if="help" class="fb-help ao:ml-auto" :text="help" testid="fb-help" side="bottom" />
  </div>
</template>
