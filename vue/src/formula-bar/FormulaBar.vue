<script setup lang="ts">
/**
 * A spreadsheet's formula bar: Name box, fx, the active cell's formula or value. Read-only by
 * default. With `editable` it is Excel's formula bar: a focus in the box asks the host to start
 * the active cell's edit session (`begin`); while `editing`, the box is a second view of the
 * host's draft (`input`), Enter/Tab/F4/Esc (and ↑/↓ while a function list is open) go to the
 * host (`key`), as does every key while the committed text is `checking`; ✓/✗ commit or cancel, a blur is reported for the host to judge. The chevron
 * grows it to five lines; its bottom edge drags to any height. `navigable`: the Name box takes a
 * typed address (`goto`, 0-based).
 */
import { computed, nextTick, onBeforeUnmount, ref } from "vue";
import { Icon } from "../icon";
import { useOfficeI18n } from "../i18n";
import { cn } from "../lib/cn";
import { parseCellAddress, type FormulaRun } from "./formulaBar";

const props = withDefaults(
  defineProps<{
    coordinate: string;
    value: string;
    editable?: boolean;
    editing?: boolean;
    navigable?: boolean;
    /** A formula being edited cut into runs, references coloured. */
    runs?: readonly FormulaRun[] | null;
    /** A function list is open: ↑/↓ go to the host too. */
    listOpen?: boolean;
    /** The committed text is still being checked: every key goes to the host, it may be the next cell's. */
    checking?: boolean;
    /** The text is the anchor formula of a spill, not this cell's own (shown greyed, as in Excel). */
    dimmed?: boolean;
  }>(),
  { editable: false, editing: false, navigable: false, runs: null, listOpen: false, checking: false, dimmed: false },
);
const emit = defineEmits<{
  /** A focus in the box of an editable cell: start the edit session. */
  (e: "begin"): void;
  /** The box's text while editing. */
  (e: "input", value: string): void;
  /** Enter, Tab, F4, Esc, or ↑/↓ with the list open, and every key while `checking`: the host decides. */
  (e: "key", ev: KeyboardEvent): void;
  /** A pointer down in the box while editing (the caret moves). */
  (e: "pointer"): void;
  (e: "blur", ev: FocusEvent): void;
  (e: "commit"): void;
  (e: "cancel"): void;
  /** A typed address: 0-based row and column. */
  (e: "goto", row: number, col: number): void;
}>();

const { t } = useOfficeI18n();

// ─── Size ───
const LINE_PX = 18;
const COLLAPSED_PX = 28;
const EXPANDED_PX = LINE_PX * 5 + 8;
const MAX_PX = LINE_PX * 20 + 8;
const expanded = ref(false);
/** Height dragged by the owner; null = the default of the state. */
const dragged = ref<number | null>(null);
const height = computed(() => (expanded.value ? (dragged.value ?? EXPANDED_PX) : COLLAPSED_PX));

function toggle() {
  expanded.value = !expanded.value;
  dragged.value = null;
}

let drag: { y: number; h: number } | null = null;
function onResizeDown(e: PointerEvent) {
  e.preventDefault();
  drag = { y: e.clientY, h: height.value };
  window.addEventListener("pointermove", onResizeMove);
  window.addEventListener("pointerup", onResizeUp);
}
function onResizeMove(e: PointerEvent) {
  if (!drag) return;
  const h = Math.min(MAX_PX, Math.max(COLLAPSED_PX, drag.h + e.clientY - drag.y));
  expanded.value = h > COLLAPSED_PX + LINE_PX / 2;
  dragged.value = expanded.value ? h : null;
}
function onResizeUp() {
  drag = null;
  window.removeEventListener("pointermove", onResizeMove);
  window.removeEventListener("pointerup", onResizeUp);
}
onBeforeUnmount(onResizeUp);

// ─── Formula box ───
function onFocus() {
  if (props.editable && !props.editing) emit("begin");
}

function onInput(e: Event) {
  if (props.editing) emit("input", (e.target as HTMLTextAreaElement).value);
}

function onKeyDown(e: KeyboardEvent) {
  const list = props.editing && props.listOpen && (e.key === "ArrowUp" || e.key === "ArrowDown");
  if (props.checking || e.key === "Escape" || list || (props.editing && (e.key === "Enter" || e.key === "Tab" || e.key === "F4"))) emit("key", e);
}

// The coloured text is a mirror under the box, which scrolls with it.
const mirror = ref<HTMLElement | null>(null);
function onScroll(e: Event) {
  const el = e.target as HTMLTextAreaElement;
  if (mirror.value) {
    mirror.value.scrollLeft = el.scrollLeft;
    mirror.value.scrollTop = el.scrollTop;
  }
}

function onPointerDown() {
  if (props.editing) emit("pointer");
}

// ─── Name box ───
const naming = ref(false);
const nameInput = ref<HTMLInputElement | null>(null);
const nameDraft = ref("");
const nameBad = ref(false);

function startNaming() {
  if (!props.navigable) return;
  nameDraft.value = props.coordinate;
  nameBad.value = false;
  naming.value = true;
  void nextTick(() => {
    nameInput.value?.focus();
    nameInput.value?.select();
  });
}

function onNameKey(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.preventDefault();
    naming.value = false;
    emit("cancel");
  } else if (e.key === "Enter") {
    e.preventDefault();
    const at = parseCellAddress(nameDraft.value);
    if (!at) {
      nameBad.value = true;
      return;
    }
    naming.value = false;
    emit("goto", at[1] - 1, at[0] - 1);
  }
}

// ─── Classes ───
const colored = computed(() => props.editing && !!props.runs);
const shownDimmed = computed(() => props.dimmed && !props.editing);

const COORD =
  "cell-coord-box ao:font-mono ao:font-semibold ao:bg-muted ao:border ao:border-solid ao:text-foreground ao:text-[0.8rem] ao:min-w-[48px] ao:h-[28px] ao:shrink-0";
const COORD_BOX = `${COORD} ao:flex ao:items-center ao:justify-center ao:px-2 ao:py-0.5 ao:rounded-[8px] ao:border-border ao:select-none`;
const COORD_INPUT = `${COORD} cell-coord-input ao:w-[72px] ao:py-0 ao:px-[6px] ao:rounded-[4px] ao:outline-none ao:select-text`;
const BTN =
  "formula-btn ao:inline-flex ao:items-center ao:justify-center ao:shrink-0 ao:w-[24px] ao:h-[28px] ao:rounded-[4px] ao:text-muted-foreground ao:hover:bg-muted";
/** The box and its coloured mirror share the text metrics, so the runs sit under the letters. */
const BOX =
  "formula-input ao:block ao:w-full ao:box-border ao:m-0 ao:py-[4px] ao:px-[12px] ao:font-mono ao:border ao:border-solid ao:border-border ao:focus:border-primary ao:focus:[box-shadow:none] ao:text-[0.8rem] ao:leading-[18px] ao:rounded-[4px] ao:resize-none ao:select-text";
// Collapsed: one line, a long formula scrolls sideways. Expanded: wrapped lines, scrolls down.
const wrapClass = computed(() =>
  expanded.value ? "ao:whitespace-pre-wrap ao:[overflow-wrap:anywhere]" : "ao:whitespace-pre ao:[scrollbar-width:none]",
);
// The mirror is the box's fill under the transparent textarea: the same colours as the box.
const mirrorClass = computed(() =>
  cn(BOX, wrapClass.value, "formula-mirror ao:absolute ao:inset-0 ao:pointer-events-none ao:z-0 ao:bg-muted ao:focus:bg-card ao:text-foreground ao:overflow-hidden"),
);
// Classes are computed once per state change, never per keystroke (the value is not read here).
const rootClass = computed(() =>
  cn(
    "formula-bar ao:relative ao:flex ao:flex-nowrap ao:shrink-0 ao:items-start ao:gap-2 ao:px-3 ao:py-[5px] ao:min-h-[38px] ao:bg-card ao:border-b ao:border-solid ao:border-border",
    expanded.value && "expanded",
  ),
);
const nameInputClass = computed(() => cn(COORD_INPUT, nameBad.value ? "bad ao:border-warning" : "ao:border-primary"));
const nameBoxClass = computed(() => cn(COORD_BOX, props.navigable && "navigable ao:cursor-text"));
const BTN_PLAIN = cn(BTN, "ao:hover:text-foreground");
const BTN_OK = cn(BTN, "ok ao:hover:text-success");
const wrapperClass = computed(() => cn("formula-input-wrapper ao:relative ao:grow ao:min-w-0", colored.value && "colored"));
const inputClass = computed(() =>
  cn(
    BOX,
    wrapClass.value,
    expanded.value ? "ao:overflow-x-hidden ao:overflow-y-auto" : "ao:overflow-x-auto ao:overflow-y-hidden",
    "ao:focus:[outline:2px_solid_transparent] ao:focus:[outline-offset:2px]",
    colored.value
      ? "ao:relative ao:z-[1] ao:text-transparent ao:bg-transparent ao:caret-foreground"
      : cn("ao:bg-muted ao:focus:bg-card", shownDimmed.value ? "ao:text-muted-foreground" : "ao:text-foreground"),
    props.editing && "editing",
    props.editable && "editable ao:cursor-text",
    shownDimmed.value && "dimmed",
  ),
);
</script>

<template>
  <div :class="rootClass">
    <!-- Name box: the active cell's address (navigable: type one and press Enter to go there) -->
    <input
      v-if="naming"
      ref="nameInput"
      v-model="nameDraft"
      :class="nameInputClass"
      data-testid="formula-name-input"
      spellcheck="false"
      autocomplete="off"
      :aria-label="t('formula_bar_address')"
      @keydown.stop="onNameKey"
      @blur="naming = false"
    />
    <div
      v-else
      :class="nameBoxClass"
      data-testid="formula-name-box"
      :title="navigable ? t('formula_bar_address_go') : t('formula_bar_address')"
      @click="startNaming"
    >
      {{ props.coordinate }}
    </div>

    <!-- ✗ / ✓ while a cell is being edited, as in Excel -->
    <template v-if="props.editing">
      <button
        type="button"
        :class="BTN_PLAIN"
        data-edit-session
        data-testid="formula-cancel"
        :title="t('formula_bar_cancel')"
        :aria-label="t('formula_bar_cancel')"
        @mousedown.prevent
        @click="emit('cancel')"
      >
        <Icon icon="mdi:close" width="16" />
      </button>
      <button
        type="button"
        :class="BTN_OK"
        data-edit-session
        data-testid="formula-commit"
        :title="t('formula_bar_commit')"
        :aria-label="t('formula_bar_commit')"
        @mousedown.prevent
        @click="emit('commit')"
      >
        <Icon icon="mdi:check" width="16" />
      </button>
    </template>

    <div class="formula-fx-badge ao:flex ao:items-center ao:justify-center ao:px-1 ao:h-[28px] ao:select-none" aria-hidden="true">
      <span class="fx-text ao:italic ao:font-bold ao:text-[0.95rem] ao:font-serif ao:text-muted-foreground">fx</span>
    </div>

    <div :class="wrapperClass">
      <div v-if="colored" ref="mirror" :class="mirrorClass" data-testid="formula-mirror" aria-hidden="true" :style="{ height: `${height}px` }"
        ><span v-for="(r, i) in props.runs" :key="i" :style="r.color ? { color: r.color } : undefined">{{ r.text }}</span></div
      >
      <textarea
        :class="inputClass"
        :data-dimmed="shownDimmed ? '1' : undefined"
        data-edit-session
        data-testid="formula-input"
        rows="1"
        spellcheck="false"
        autocomplete="off"
        :wrap="expanded ? 'soft' : 'off'"
        :readonly="!props.editing"
        :value="props.value"
        :placeholder="t('formula_bar_placeholder')"
        :aria-label="t('formula_bar_placeholder')"
        :style="{ height: `${height}px` }"
        @focus="onFocus"
        @input="onInput"
        @keydown="onKeyDown"
        @pointerdown="onPointerDown"
        @scroll="onScroll"
        @blur="props.editing && emit('blur', $event)"
      ></textarea>
    </div>

    <button
      type="button"
      :class="BTN_PLAIN"
      data-testid="formula-expand"
      :aria-expanded="expanded"
      :title="expanded ? t('formula_bar_collapse') : t('formula_bar_expand')"
      :aria-label="expanded ? t('formula_bar_collapse') : t('formula_bar_expand')"
      @mousedown.prevent
      @click="toggle"
    >
      <Icon :icon="expanded ? 'mdi:chevron-up' : 'mdi:chevron-down'" width="16" />
    </button>
    <div
      class="formula-resize ao:absolute ao:left-0 ao:right-0 ao:bottom-[-3px] ao:h-[6px] ao:cursor-ns-resize ao:z-[1]"
      data-testid="formula-resize"
      aria-hidden="true"
      @pointerdown="onResizeDown"
    ></div>
  </div>
</template>
