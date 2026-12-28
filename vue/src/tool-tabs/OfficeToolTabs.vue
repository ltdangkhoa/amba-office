<script setup lang="ts">
/**
 * A toolbar with tabs, for sheets, Word pages and slides: a row of tabs with a status area and the commands that
 * are always there, and below it the commands of the open tab (an `OfficeFormatBar`). A click opens a tab, a
 * double-click folds the commands away. The panels of the other tabs stay in the page, hidden.
 *
 * The `status` slot is what is seen with every tab; `control-<id>` slots draw `custom` controls.
 */
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useId } from "vue";
import { FormatBarControl, OfficeFormatBar } from "../format-bar";
import { HelpTip } from "../help-tip";
import { useOfficeI18n } from "../i18n";
import { cn } from "../lib/cn";
import { arrange, type ToolbarSetup, type ToolCommand, type ToolTab } from "./toolTabs";
import { useTabChoice } from "./useTabChoice";

const props = withDefaults(
  defineProps<{
    tabs: ToolTab[];
    /** Commands right of the tabs, always shown. */
    end?: ToolCommand[];
    /** Text of the one [?] at the right end, with every tab; the open tab's own text comes before it. */
    help?: string;
    /** What the host changes. */
    setup?: ToolbarSetup;
    /** Said to screen readers of the commands' row; each control has its own `disabled`. */
    disabled?: boolean;
    /** Test id of the commands' row. */
    testid?: string;
  }>(),
  { end: () => [], help: "", setup: undefined, disabled: false, testid: "office-format-bar" },
);
const emit = defineEmits<{ (e: "run", id: string, value?: string): void; (e: "done"): void }>();
const { t } = useOfficeI18n();
const uid = useId();

const shown = computed(() => arrange(props.tabs, props.end, props.setup));
const { open, folded, click, doubleClick } = useTabChoice(() => shown.value.tabs);

const helpText = computed(() => [shown.value.tabs.find((x) => x.id === open.value)?.help, props.help].filter(Boolean).join("\n\n"));

/** A command of the host runs its own function, any other is the editor's. */
function run(id: string, value?: string) {
  const own = props.setup?.add?.find((a) => a.control.id === id);
  if (own) own.run?.(value);
  else emit("run", id, value);
}
function runEnd(id: string, value?: string) {
  run(id, value);
  emit("done");
}

const list = ref<HTMLElement | null>(null);
/** The arrow keys go from tab to tab and open it, Home and End to the first and the last. */
function onTabKey(e: KeyboardEvent) {
  const ids = shown.value.tabs.map((x) => x.id);
  const at = ids.indexOf(open.value ?? "");
  const to = { ArrowRight: (at + 1) % ids.length, ArrowLeft: (at - 1 + ids.length) % ids.length, Home: 0, End: ids.length - 1 }[e.key];
  if (to === undefined || e.metaKey || e.ctrlKey || e.altKey) return;
  e.preventDefault();
  click(ids[to], 0);
  void nextTick(() => list.value?.querySelector<HTMLElement>("[aria-selected='true']")?.focus());
}
/** Plain keys pressed in the toolbar are not the document's; Escape goes back to it. */
function onKey(e: KeyboardEvent) {
  if (e.metaKey || e.ctrlKey || e.altKey) return;
  e.stopPropagation();
  if (e.key === "Escape") emit("done");
}

/**
 * Set by the width, for the tabs here and the notices in the `status` slot. Not a container query: with a size container
 * in the page, a style that a canvas asks for needs a layout, which cost the first frame of a sheet 17 ms.
 */
const root = ref<HTMLElement | null>(null);
const room = ref<"" | "narrow" | "narrow tight">("");
let observer: ResizeObserver | null = null;
onMounted(() => {
  if (typeof ResizeObserver === "undefined" || !root.value) return;
  observer = new ResizeObserver((entries) => {
    const width = entries[0]?.contentRect.width;
    if (width) room.value = width <= 480 ? "narrow tight" : width <= 640 ? "narrow" : "";
  });
  observer.observe(root.value);
});
onBeforeUnmount(() => observer?.disconnect());

const tabClass = (on: boolean) =>
  cn(
    "ott-tab ao:h-[28px] ao:px-[10px] ao:[.tight_&]:px-[6px] ao:whitespace-nowrap ao:border-b-2 ao:border-transparent ao:text-muted-foreground ao:hover:text-foreground ao:focus-visible:outline-hidden ao:focus-visible:ring-2 ao:focus-visible:ring-inset ao:focus-visible:ring-ring",
    on && "on ao:border-primary ao:text-primary ao:hover:text-primary",
  );
</script>

<template>
  <div ref="root" class="office-tool-tabs ao:relative ao:z-[5] ao:min-w-0 ao:shrink-0 ao:bg-card ao:text-[12px]" :class="room" data-testid="office-tool-tabs" @keydown="onKey">
    <div :class="cn('ott-row ao:flex ao:flex-wrap ao:items-center ao:gap-x-[4px] ao:px-[6px]', (folded || !open) && 'ao:border-b ao:border-border')">
      <div ref="list" class="ott-tabs ao:flex ao:items-center" role="tablist" :aria-label="t('tool_tabs_label')" @keydown="onTabKey">
        <button
          v-for="tab in shown.tabs"
          :id="`${uid}-tab-${tab.id}`"
          :key="tab.id"
          type="button"
          role="tab"
          :class="tabClass(tab.id === open)"
          :title="t('tool_tabs_fold')"
          :aria-selected="tab.id === open"
          :aria-controls="`${uid}-panel-${tab.id}`"
          :tabindex="tab.id === open ? 0 : -1"
          :data-testid="`tool-tab-${tab.id}`"
          @mousedown.prevent
          @click="click(tab.id, $event.detail)"
          @dblclick="doubleClick"
        >
          {{ tab.label }}
        </button>
      </div>
      <div class="ott-status ao:flex ao:flex-auto ao:items-center ao:justify-end ao:gap-[4px]"><slot name="status" /></div>
      <div class="ott-end ao:flex ao:items-center ao:gap-[1px]" data-testid="tool-tabs-end">
        <FormatBarControl v-for="c in shown.end" :key="c.id" :control="c" :recent="[]" @run="runEnd" @done="emit('done')">
          <template v-for="(_, name) in $slots" #[name]="sp"><slot :name="name" v-bind="sp" /></template>
        </FormatBarControl>
        <HelpTip v-if="helpText" class="ao:ml-[4px]" content-class="ao:max-w-[420px]" :text="helpText" testid="tool-tabs-help" side="bottom" />
      </div>
    </div>
    <div class="ott-commands" :hidden="folded || !open" :aria-disabled="disabled" :data-testid="testid">
      <div v-for="tab in shown.tabs" :id="`${uid}-panel-${tab.id}`" :key="tab.id" role="tabpanel" :aria-labelledby="`${uid}-tab-${tab.id}`" :hidden="tab.id !== open" :data-tool-tab="tab.id">
        <OfficeFormatBar fit named :controls="tab.controls" :label="tab.label" :more-label="t('tool_tabs_more')" :testid="`tool-bar-${tab.id}`" @run="run" @done="emit('done')">
          <template v-for="(_, name) in $slots" #[name]="sp"><slot :name="name" v-bind="sp" /></template>
        </OfficeFormatBar>
      </div>
    </div>
  </div>
</template>
