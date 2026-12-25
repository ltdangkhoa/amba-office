<script setup lang="ts">
/**
 * The page setup dialog of the PDF export: sheets, orientation, paper, scaling, print area, repeated
 * title rows, gridlines, headings and margins, with a live preview of the pages (the count, previous
 * and next) painted from the host's display lists. State and calls live in `useSheetPdfExport`. Draw it
 * in a `dialogs` slot of `SheetEditor` while `pdf.open` is true.
 */
import { computed, nextTick, onMounted, ref } from "vue";
import { HelpTip } from "../help-tip";
import { Icon } from "../icon";
import type { SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import type { FitChoice, MarginChoice, PaperChoice, SheetsMode } from "./sheetPdfChoices";
import SheetPdfPage from "./SheetPdfPage.vue";
import type { SheetPdfExport } from "./useSheetPdfExport";

const props = defineProps<{
  pdf: SheetPdfExport;
  sheetNames: string[];
  /** The host's texts. */
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
}>();
const emit = defineEmits<{ (e: "close"): void }>();
const box = ref<HTMLElement | null>(null);
const p = props.pdf;

/** Preview box, CSS px. */
const BOX_W = 300;
const BOX_H = 380;
const scale = computed(() => {
  const s = p.pageSize.value;
  return s ? Math.min(BOX_W / s.width, BOX_H / s.height) : 1;
});
const dpr = typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1;
const total = computed(() => p.layout.value?.total ?? 0);

const papers = ["a4", "a3", "letter"] as const;
/** Paper names are the same in every language. */
const PAPER_LABELS: Record<(typeof papers)[number], string> = { a4: "A4", a3: "A3", letter: "Letter" };
const fits: Array<{ v: FitChoice; key: "sheet_pdf_fit_actual" | "sheet_pdf_fit_width" | "sheet_pdf_fit_page" | "sheet_pdf_fit_custom" }> = [
  { v: "actual", key: "sheet_pdf_fit_actual" },
  { v: "width", key: "sheet_pdf_fit_width" },
  { v: "page", key: "sheet_pdf_fit_page" },
  { v: "custom", key: "sheet_pdf_fit_custom" },
];
const margins: Array<{ v: MarginChoice; key: "sheet_pdf_margins_normal" | "sheet_pdf_margins_narrow" | "sheet_pdf_margins_wide" }> = [
  { v: "normal", key: "sheet_pdf_margins_normal" },
  { v: "narrow", key: "sheet_pdf_margins_narrow" },
  { v: "wide", key: "sheet_pdf_margins_wide" },
];

const areaLabel = computed(() => {
  const v = p.choices.printArea ?? p.fileArea.value;
  return p.choices.printArea === "" || !v ? props.text("sheet_pdf_area_content") : v;
});
const titlesLabel = computed(() => {
  const v = p.choices.titleRows ?? p.fileTitles.value;
  return v ? v : props.text("sheet_pdf_titles_none");
});

function onMode(e: Event) {
  const m = (e.target as HTMLSelectElement).value as SheetsMode;
  p.setMode(m, m === "chosen" ? [p.sheet.value] : undefined);
}

function toggleSheet(name: string, on: boolean) {
  const next = props.sheetNames.filter((n) => (n === name ? on : p.chosen.value.includes(n)));
  p.setMode("chosen", next);
}

function close() {
  p.close();
  emit("close");
}

function onKey(e: KeyboardEvent) {
  e.stopPropagation();
  if (e.key === "Escape") {
    e.preventDefault();
    close();
  }
}

onMounted(() => nextTick(() => box.value?.querySelector<HTMLElement>("select")?.focus()));
</script>

<template>
  <div class="sheet-pdf-backdrop" @pointerdown.self="close">
    <div ref="box" class="sheet-pdf-dialog" role="dialog" :aria-label="text('sheet_pdf_title')" data-testid="sheet-pdf-dialog" @keydown="onKey">
      <div class="sheet-pdf-head">
        <span class="sheet-pdf-title">{{ text("sheet_pdf_title") }}</span>
        <HelpTip :text="text('sheet_pdf_help')" testid="sheet-pdf-help" side="bottom" />
      </div>
      <div class="sheet-pdf-body">
        <div class="sheet-pdf-form">
          <label class="sheet-pdf-row">
            <span>{{ text("sheet_pdf_sheets") }}</span>
            <select :value="p.mode.value" data-testid="sheet-pdf-mode" @change="onMode">
              <option value="all">{{ text("sheet_pdf_sheets_all") }}</option>
              <option value="current">{{ text("sheet_pdf_sheets_current") }}</option>
              <option value="chosen">{{ text("sheet_pdf_sheets_chosen") }}</option>
            </select>
          </label>
          <div v-if="p.mode.value === 'chosen'" class="sheet-pdf-names" data-testid="sheet-pdf-names">
            <label v-for="n in sheetNames" :key="n" class="sheet-pdf-name">
              <input type="checkbox" :checked="p.chosen.value.includes(n)" :data-sheet="n" @change="toggleSheet(n, ($event.target as HTMLInputElement).checked)" />{{ n }}
            </label>
          </div>

          <div class="sheet-pdf-row">
            <span>{{ text("sheet_pdf_orientation") }}</span>
            <div class="sheet-pdf-seg">
              <button v-for="o in (['portrait', 'landscape'] as const)" :key="o" type="button" :class="{ on: p.choices.orientation === o }" :data-testid="`sheet-pdf-${o}`" @click="p.set('orientation', o)">
                {{ text(o === "portrait" ? "sheet_pdf_portrait" : "sheet_pdf_landscape") }}
              </button>
            </div>
          </div>

          <label class="sheet-pdf-row">
            <span>{{ text("sheet_pdf_paper") }}</span>
            <select :value="p.choices.paper" data-testid="sheet-pdf-paper" @change="p.set('paper', ($event.target as HTMLSelectElement).value as PaperChoice)">
              <option v-for="x in papers" :key="x" :value="x">{{ PAPER_LABELS[x] }}</option>
              <option v-if="p.choices.paper === 'other'" value="other">{{ text("sheet_pdf_paper_other") }}</option>
            </select>
          </label>

          <label class="sheet-pdf-row">
            <span>{{ text("sheet_pdf_fit") }}</span>
            <select :value="p.choices.fit" data-testid="sheet-pdf-fit" @change="p.set('fit', ($event.target as HTMLSelectElement).value as FitChoice)">
              <option v-for="f in fits" :key="f.v" :value="f.v">{{ text(f.key) }}</option>
            </select>
          </label>
          <label v-if="p.choices.fit === 'custom'" class="sheet-pdf-row">
            <span>{{ text("sheet_pdf_scale") }}</span>
            <input type="number" min="10" max="400" step="5" class="sheet-pdf-num" :value="p.choices.scale" data-testid="sheet-pdf-scale" @change="p.set('scale', Number(($event.target as HTMLInputElement).value))" />
          </label>

          <label class="sheet-pdf-row">
            <span>{{ text("sheet_pdf_margins") }}</span>
            <select :value="p.choices.margins" data-testid="sheet-pdf-margins" @change="p.set('margins', ($event.target as HTMLSelectElement).value as MarginChoice)">
              <option v-for="m in margins" :key="m.v" :value="m.v">{{ text(m.key) }}</option>
              <option v-if="p.choices.margins === 'other'" value="other">{{ text("sheet_pdf_margins_other") }}</option>
            </select>
          </label>

          <div class="sheet-pdf-row" :class="{ off: !p.currentOnly.value }">
            <span class="sheet-pdf-name">{{ text("sheet_pdf_area") }}<HelpTip :text="text('sheet_pdf_area_tip')" testid="sheet-pdf-area-help" side="bottom" /></span>
            <div class="sheet-pdf-pick">
              <span class="sheet-pdf-value" data-testid="sheet-pdf-area">{{ areaLabel }}</span>
              <button type="button" :disabled="!p.currentOnly.value" data-testid="sheet-pdf-area-from-selection" :title="text('sheet_pdf_from_selection')" :aria-label="text('sheet_pdf_from_selection')" @click="p.areaFromSelection()">
                <Icon icon="mdi:selection-drag" width="14" />
              </button>
              <button type="button" :disabled="!p.currentOnly.value" data-testid="sheet-pdf-area-clear" :title="text('sheet_pdf_clear')" :aria-label="text('sheet_pdf_clear')" @click="p.set('printArea', '')">
                <Icon icon="mdi:close" width="14" />
              </button>
            </div>
          </div>
          <div class="sheet-pdf-row" :class="{ off: !p.currentOnly.value }">
            <span>{{ text("sheet_pdf_titles") }}</span>
            <div class="sheet-pdf-pick">
              <span class="sheet-pdf-value" data-testid="sheet-pdf-titles">{{ titlesLabel }}</span>
              <button type="button" :disabled="!p.currentOnly.value" data-testid="sheet-pdf-titles-from-selection" :title="text('sheet_pdf_from_selection')" :aria-label="text('sheet_pdf_from_selection')" @click="p.titlesFromSelection()">
                <Icon icon="mdi:selection-drag" width="14" />
              </button>
              <button type="button" :disabled="!p.currentOnly.value" data-testid="sheet-pdf-titles-clear" :title="text('sheet_pdf_clear')" :aria-label="text('sheet_pdf_clear')" @click="p.set('titleRows', '')">
                <Icon icon="mdi:close" width="14" />
              </button>
            </div>
          </div>

          <label class="sheet-pdf-check">
            <input type="checkbox" :checked="p.choices.gridLines" data-testid="sheet-pdf-gridlines" @change="p.set('gridLines', ($event.target as HTMLInputElement).checked)" />{{ text("sheet_pdf_gridlines") }}
          </label>
          <label class="sheet-pdf-check">
            <input type="checkbox" :checked="p.choices.headings" data-testid="sheet-pdf-headings" @change="p.set('headings', ($event.target as HTMLInputElement).checked)" />{{ text("sheet_pdf_headings") }}
          </label>
          <label v-if="p.canSave.value" class="sheet-pdf-check save">
            <input v-model="p.saveToFile.value" type="checkbox" data-testid="sheet-pdf-save" />{{ text("sheet_pdf_save") }}
            <HelpTip :text="text('sheet_pdf_save_tip')" testid="sheet-pdf-save-help" side="bottom" />
          </label>
        </div>

        <div class="sheet-pdf-preview" :aria-label="text('sheet_pdf_preview')">
          <div class="sheet-pdf-paper" :style="{ width: `${BOX_W}px`, height: `${BOX_H}px` }">
            <SheetPdfPage
              v-if="p.pageSize.value"
              :page="p.page.value"
              :list="p.pageList.value"
              :width-pt="p.pageSize.value.width"
              :height-pt="p.pageSize.value.height"
              :scale="scale"
              :dpr="dpr"
              data-testid="sheet-pdf-page"
            />
            <span v-else-if="p.loading.value" class="sheet-pdf-muted">{{ text("sheet_pdf_loading") }}</span>
            <span v-else-if="!p.error.value" class="sheet-pdf-muted" data-testid="sheet-pdf-empty">{{ text("sheet_pdf_empty") }}</span>
          </div>
          <div class="sheet-pdf-nav">
            <button type="button" :disabled="p.page.value <= 0" :aria-label="text('sheet_pdf_prev')" data-testid="sheet-pdf-prev" @click="p.go(p.page.value - 1)"><Icon icon="mdi:chevron-left" width="16" /></button>
            <span data-testid="sheet-pdf-count">{{ total ? text("sheet_pdf_page_of", { n: p.page.value + 1, total }) : "" }}</span>
            <button type="button" :disabled="p.page.value >= total - 1" :aria-label="text('sheet_pdf_next')" data-testid="sheet-pdf-next" @click="p.go(p.page.value + 1)"><Icon icon="mdi:chevron-right" width="16" /></button>
          </div>
          <span class="sheet-pdf-total" data-testid="sheet-pdf-total">{{ p.layout.value ? text("sheet_pdf_pages", { n: total }) : "" }}</span>
        </div>
      </div>
      <div v-if="p.error.value" class="sheet-pdf-error" role="alert" data-testid="sheet-pdf-error">{{ p.error.value }}</div>
      <div class="sheet-pdf-buttons">
        <button type="button" class="sheet-pdf-btn" @click="close">{{ text("sheet_pdf_cancel") }}</button>
        <button type="button" class="sheet-pdf-btn primary" :disabled="p.exporting.value || !total" data-testid="sheet-pdf-export" @click="p.exportPdf()">
          {{ p.exporting.value ? text("sheet_pdf_exporting") : text("sheet_pdf_do_export") }}
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.sheet-pdf-backdrop {
  position: absolute;
  inset: 0;
  z-index: 30;
  display: flex;
  align-items: flex-start;
  justify-content: center;
  box-sizing: border-box;
  padding-top: 24px;
  background: var(--ao-dialog-shade);
}

.sheet-pdf-dialog {
  display: flex;
  flex-direction: column;
  gap: 10px;
  box-sizing: border-box;
  max-width: calc(100% - 24px);
  max-height: calc(100% - 32px);
  overflow: auto;
  padding: 12px 14px;
  font-size: 13px;
  background: var(--ao-color-card);
  color: var(--ao-color-foreground);
  border: 1px solid var(--ao-color-border);
  border-radius: 8px;
  box-shadow: var(--ao-shadow-dropdown);
}

.sheet-pdf-head {
  display: flex;
  align-items: center;
  gap: 4px;
}

.sheet-pdf-title {
  font-weight: 500;
}

.sheet-pdf-body {
  display: flex;
  flex-wrap: wrap;
  gap: 16px;
}

.sheet-pdf-form {
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 260px;
}

.sheet-pdf-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.sheet-pdf-row.off {
  opacity: 0.55;
}

.sheet-pdf-row select,
.sheet-pdf-row .sheet-pdf-num {
  box-sizing: border-box;
  margin: 0;
  font-family: inherit;
  font-size: 12px;
  padding: 2px 6px;
  border: 1px solid var(--ao-color-border);
  border-radius: 4px;
  background: var(--ao-color-muted);
  color: var(--ao-color-foreground);
}

.sheet-pdf-num {
  width: 72px;
}

.sheet-pdf-check,
.sheet-pdf-name {
  display: flex;
  align-items: center;
  gap: 4px;
}

.sheet-pdf-check {
  gap: 8px;
}

.sheet-pdf-check.save {
  padding-top: 4px;
}

.sheet-pdf-check input,
.sheet-pdf-name input {
  margin: 0;
}

.sheet-pdf-names {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 12px;
  font-size: 12px;
  max-height: 96px;
  overflow: auto;
}

.sheet-pdf-seg {
  display: inline-flex;
  border: 1px solid var(--ao-color-border);
  border-radius: 4px;
  overflow: hidden;
}

.sheet-pdf-seg button,
.sheet-pdf-pick button,
.sheet-pdf-nav button,
.sheet-pdf-btn {
  margin: 0;
  font-family: inherit;
}

.sheet-pdf-seg button {
  padding: 2px 10px;
  font-size: 12px;
  color: inherit;
  background: transparent;
  border: 0;
}

.sheet-pdf-seg button.on {
  background: var(--ao-color-primary);
  color: var(--ao-color-card);
}

.sheet-pdf-pick {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}

.sheet-pdf-pick button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  padding: 0;
  background: transparent;
  border: 0;
  border-radius: 4px;
  color: var(--ao-color-muted-foreground);
}

.sheet-pdf-pick button:hover:not(:disabled) {
  background: var(--ao-color-muted);
  color: var(--ao-color-foreground);
}

.sheet-pdf-value {
  font-size: 12px;
  color: var(--ao-color-muted-foreground);
  max-width: 140px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.sheet-pdf-preview {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
}

.sheet-pdf-paper {
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--ao-color-muted);
  border-radius: 4px;
}

.sheet-pdf-nav {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
}

.sheet-pdf-nav button {
  display: inline-flex;
  padding: 0;
  background: transparent;
  border: 0;
  border-radius: 4px;
  color: var(--ao-color-muted-foreground);
}

.sheet-pdf-nav button:disabled {
  opacity: 0.4;
}

.sheet-pdf-total,
.sheet-pdf-muted {
  font-size: 12px;
  color: var(--ao-color-muted-foreground);
}

.sheet-pdf-error {
  font-size: 12px;
  color: var(--ao-color-destructive);
}

.sheet-pdf-buttons {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}

.sheet-pdf-btn {
  padding: 3px 12px;
  font-size: 12px;
  color: inherit;
  background: transparent;
  border: 1px solid var(--ao-color-border);
  border-radius: 4px;
}

.sheet-pdf-btn.primary {
  background: var(--ao-color-primary);
  color: var(--ao-color-card);
  border-color: var(--ao-color-primary);
}

.sheet-pdf-btn:disabled {
  opacity: 0.5;
}
</style>
