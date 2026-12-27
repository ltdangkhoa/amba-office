<script setup lang="ts">
/**
 * One control of the office format bar: a toggle or button, a combobox (font, size), a colour
 * picker, a size grid or a dropdown menu. Buttons keep the document's focus (`mousedown.prevent`),
 * so the grid or page still takes the keys afterwards.
 */
import { computed, nextTick, onBeforeUnmount, ref } from "vue";
import { Icon } from "../icon";
import { cn } from "../lib/cn";
import { clipOf } from "./clip";
import type { FormatControl, FormatOption } from "./formatBar";
import FormatBarGrid from "./FormatBarGrid.vue";
import FormatBarPalette from "./FormatBarPalette.vue";

const props = defineProps<{
  control: FormatControl;
  disabled?: boolean;
  recent: string[];
  /** A row of a list, with its name; a popup opens below it, inside the list. */
  named?: boolean;
}>();
const emit = defineEmits<{ (e: "run", id: string, value?: string): void; (e: "done"): void }>();

const open = ref(false);
const root = ref<HTMLElement | null>(null);
const draft = ref<string | null>(null);

const tip = computed(() => {
  const c = props.control;
  if (c.kind === "separator" || c.kind === "custom") return "";
  return c.shortcut ? `${c.label} (${c.shortcut})` : c.label;
});
const testid = computed(() => (props.control.kind !== "separator" && props.control.testid) || `fb-${props.control.id}`);
const off = computed(() => props.disabled || (props.control.kind !== "separator" && !!props.control.disabled));

function onOutside(e: PointerEvent) {
  if (root.value && !root.value.contains(e.target as Node)) close();
}
function onKey(e: KeyboardEvent) {
  if (e.key === "Escape") close();
}
function toggle() {
  if (off.value) return;
  open.value = !open.value;
  if (open.value) {
    document.addEventListener("pointerdown", onOutside, true);
    document.addEventListener("keydown", onKey, true);
    void nextTick(place);
  } else close();
}

const pop = ref<HTMLElement | null>(null);
/** How far the popup is moved left, px, so that it is not cut off at the right end. */
const shift = ref(0);
/** Keeps the popup inside what cuts it off: the window and every ancestor that hides its overflow. */
function place() {
  const el = pop.value;
  if (!el) return;
  shift.value = 0;
  if (props.named) return void el.scrollIntoView?.({ block: "nearest" });
  const { left, right } = clipOf(el);
  const r = el.getBoundingClientRect();
  shift.value = Math.max(0, Math.min(r.right + 4 - right, r.left - left - 4));
}
function close() {
  open.value = false;
  document.removeEventListener("pointerdown", onOutside, true);
  document.removeEventListener("keydown", onKey, true);
}
onBeforeUnmount(close);

function run(value?: string) {
  if (off.value) return;
  close();
  emit("run", props.control.id, value);
}

/** The combobox committed a typed or picked value. */
function commitSelect(e: Event) {
  const el = e.target as HTMLInputElement;
  const v = el.value.trim();
  draft.value = null;
  if (props.control.kind === "select" && v && v !== props.control.value) run(v);
  emit("done");
}

/** A click in the popup keeps the document's focus, except in a field (the grid's size inputs). */
function keepFocus(e: MouseEvent) {
  if (!(e.target as HTMLElement).closest("input")) e.preventDefault();
}

function swatch(o: FormatOption) {
  const p = o.preview;
  if (!p) return {};
  return {
    fontWeight: p.bold ? "700" : undefined,
    color: p.color ? `#${p.color}` : undefined,
    background: p.fill ? `#${p.fill}` : undefined,
    borderBottom: p.underlined ? "2px solid currentColor" : undefined,
  };
}

const BTN =
  "fb-btn ao:relative ao:inline-flex ao:items-center ao:justify-center ao:gap-[2px] ao:min-w-[26px] ao:h-[26px] ao:px-[4px] ao:rounded-[4px] ao:text-foreground ao:hover:not-disabled:bg-muted ao:disabled:opacity-45";
/** A pressed or open button: tinted in the accent colour (hover still shows the hover tint). */
const BTN_ON = "on ao:bg-primary/15 ao:text-primary";
const btnClass = computed(() => {
  const c = props.control;
  const on = c.kind === "toggle" || c.kind === "button" ? !!c.active : open.value;
  return cn(BTN, on && BTN_ON, c.kind === "menu" && !!c.text && "wide", props.named && "ao:flex ao:w-full ao:justify-start ao:gap-[8px] ao:px-[8px] ao:text-[12px]");
});
/** The control's name in a list, with its keys at the end. */
const NAME = "fb-name ao:flex-1 ao:min-w-0 ao:truncate ao:text-left";
const KEYS = "fb-keys ao:text-muted-foreground";
const popClass = computed(() =>
  cn(
    "fb-pop ao:p-[4px] ao:min-w-[180px]",
    props.named
      ? "ao:mb-[4px] ao:ml-[24px] ao:max-h-[240px] ao:overflow-y-auto"
      : "ao:absolute ao:top-[calc(100%+4px)] ao:left-0 ao:z-30 ao:max-h-[360px] ao:overflow-y-auto ao:rounded-[8px] ao:border ao:border-border ao:bg-popover ao:shadow-[0_8px_24px_rgb(0_0_0/0.18)]",
  ),
);
/**
 * The menu button's text has a fixed width: the label changes with the selection, and a label
 * that grew or shrank would re-fit the bar and move the controls after it into "more" under the
 * pointer.
 */
const TEXT = "fb-text ao:text-[12px] ao:w-[96px] ao:text-left ao:truncate";
const itemClass = (o: FormatOption) =>
  cn(
    "fb-item ao:flex ao:items-center ao:gap-[8px] ao:w-full ao:px-[8px] ao:py-[4px] ao:rounded-[4px] ao:text-[12px] ao:text-left ao:text-foreground ao:hover:bg-muted ao:disabled:opacity-40 ao:disabled:cursor-default",
    o.active && "on ao:text-primary",
  );
</script>

<template>
  <span v-if="control.kind === 'separator'" class="fb-sep ao:w-[1px] ao:self-stretch ao:mx-[3px] ao:my-[4px] ao:bg-border" aria-hidden="true"></span>
  <span v-else-if="control.kind === 'custom'" :class="cn('fb-custom', named && 'ao:flex ao:items-center ao:gap-[8px] ao:px-[8px] ao:py-[2px] ao:text-[12px]')">
    <span v-if="named" :class="NAME">{{ control.label }}</span>
    <component :is="control.component" v-if="control.component" /><slot v-else :name="`control-${control.id}`" />
  </span>
  <button
    v-else-if="control.kind === 'toggle' || control.kind === 'button'"
    type="button"
    :class="btnClass"
    :title="tip"
    :aria-label="control.label"
    :aria-pressed="control.kind === 'toggle' ? control.active : undefined"
    :disabled="off"
    :data-testid="testid"
    @mousedown.prevent
    @click="run()"
    @dblclick="control.dblValue !== undefined && run(control.dblValue)"
  >
    <Icon :icon="control.icon" width="16" />
    <template v-if="named">
      <span :class="NAME">{{ control.label }}</span>
      <span v-if="control.shortcut" :class="KEYS">{{ control.shortcut }}</span>
    </template>
  </button>
  <span v-else-if="control.kind === 'select'" :class="cn('fb-select', named && 'ao:flex ao:items-center ao:gap-[8px] ao:px-[8px] ao:py-[2px] ao:text-[12px]')" :title="tip">
    <span v-if="named" :class="NAME">{{ control.label }}</span>
    <input
      class="fb-input ao:h-[24px] ao:text-[12px] ao:px-[6px] ao:rounded-[4px] ao:border ao:border-border ao:bg-muted ao:text-foreground ao:outline-hidden ao:focus:border-primary"
      :style="{ width: `${control.width}px` }"
      :value="draft ?? control.value"
      :list="`fb-list-${control.id}`"
      :inputmode="control.numeric ? 'decimal' : undefined"
      :aria-label="control.label"
      :disabled="off"
      :data-testid="testid"
      @input="draft = ($event.target as HTMLInputElement).value"
      @change="commitSelect"
      @keydown.enter.prevent="($event.target as HTMLInputElement).blur()"
      @keydown.escape.prevent="draft = null; emit('done')"
    />
    <datalist :id="`fb-list-${control.id}`">
      <option v-for="o in control.options" :key="o.value" :value="o.value">{{ o.label }}</option>
    </datalist>
  </span>
  <span v-else ref="root" :class="cn('fb-pop-host', named ? 'ao:block' : 'ao:relative ao:inline-flex')">
    <button
      type="button"
      :class="btnClass"
      :title="tip"
      :aria-label="control.label"
      aria-haspopup="true"
      :aria-expanded="open"
      :disabled="off"
      :data-testid="testid"
      @mousedown.prevent
      @click="toggle"
    >
      <Icon :icon="control.icon" width="16" />
      <span
        v-if="control.kind === 'color'"
        :class="named ? 'ao:left-[9px]' : 'ao:left-[5px]'"
        class="fb-color-bar ao:absolute ao:bottom-[3px] ao:w-[14px] ao:h-[3px] ao:rounded-[1px] ao:shadow-[inset_0_0_0_1px_rgb(0_0_0/0.15)]"
        :style="{ background: control.value ? `#${control.value}` : 'transparent' }"
      ></span>
      <span v-if="named" :class="NAME">{{ control.label }}</span>
      <span v-else-if="control.kind === 'menu' && control.text" :class="TEXT">{{ control.text }}</span>
      <Icon icon="mdi:menu-down" width="12" class="fb-caret ao:-ml-[2px] ao:text-muted-foreground" />
    </button>
    <div
      v-if="open"
      ref="pop"
      :style="shift ? { transform: `translateX(-${shift}px)` } : undefined"
      :class="popClass"
      role="menu"
      :data-testid="`fb-pop-${control.id}`"
      @mousedown="keepFocus"
    >
      <FormatBarPalette
        v-if="control.kind === 'color'"
        :value="control.value"
        :recent="recent"
        :none-label="control.noneLabel"
        :recent-label="control.recentLabel"
        :required="control.required"
        @pick="(c: string) => run(c)"
      />
      <FormatBarGrid
        v-else-if="control.kind === 'grid'"
        :rows-label="control.rowsLabel"
        :cols-label="control.colsLabel"
        :insert-label="control.insertLabel"
        :max-rows="control.maxRows"
        :max-cols="control.maxCols"
        :testid="control.testid"
        @pick="(r: number, c: number) => run(`${r}x${c}`)"
      />
      <template v-else-if="control.kind === 'menu'">
        <template v-for="o in control.options" :key="o.value">
          <div v-if="o.groupStart" class="fb-menu-sep ao:h-[1px] ao:my-[4px] ao:bg-border"></div>
          <button type="button" role="menuitem" :class="itemClass(o)" :disabled="o.disabled" :data-testid="o.testid ?? `fb-${control.id}-${o.value}`" @click="run(o.value)">
            <Icon v-if="o.icon" :icon="o.icon" width="16" />
            <span class="fb-item-label ao:flex-1 ao:px-[4px] ao:py-[1px] ao:rounded-[3px]" :style="swatch(o)">{{ o.label }}</span>
            <Icon v-if="o.active" icon="mdi:check" width="14" class="fb-check" />
          </button>
        </template>
      </template>
    </div>
  </span>
</template>
