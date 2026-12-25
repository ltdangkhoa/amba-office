<script setup lang="ts">
/**
 * "Page setup" of the Word page view: paper size, orientation and margins of the
 * section in view or of the whole file, with presets (among them the Vietnamese administrative
 * layout of Decree 30/2020). Opens with the current section's page (`useWordPage.readout`);
 * "Apply" writes it as one edit (one undo step).
 */
import { computed, reactive, ref, watch } from "vue";
import { HelpTip } from "../help-tip";
import { useWordPort } from "./port";
import type { WordTextKey } from "./wordMessages";
import type { DocxPageSetup, DocxPaperName } from "./types";
import { matchPreset, PAGE_PRESETS, type PresetId } from "./pageSetupPresets";
import type { useWordPage } from "./useWordPage";

const props = defineProps<{ page: ReturnType<typeof useWordPage> }>();
const {
  t,
  dialog: { Dialog, DialogContent, DialogDescription, DialogTitle },
} = useWordPort<WordTextKey>();

const PAPERS: DocxPaperName[] = ["A4", "A5", "Letter", "Legal"];
const PRESET_LABEL: Record<PresetId, WordTextKey> = { normal: "wpage_preset_normal", congVan: "wpage_preset_congVan", narrow: "wpage_preset_narrow", landscape: "wpage_preset_landscape" };
const MARGINS = [
  ["top", "wpage_margin_top"],
  ["bottom", "wpage_margin_bottom"],
  ["left", "wpage_margin_left"],
  ["right", "wpage_margin_right"],
] as const satisfies ReadonlyArray<readonly [string, WordTextKey]>;
const form = reactive({ paper: "A4", w: 210, h: 297, orientation: "portrait" as "portrait" | "landscape", top: 25.4, right: 25.4, bottom: 25.4, left: 25.4, scope: "all" as "all" | "current" });
const busy = ref(false);

const sections = computed(() => props.page.readout.value?.sections ?? 1);
const preset = computed<PresetId | null>(() => (form.paper === "custom" ? null : matchPreset(form.paper, form.orientation, { top: form.top, right: form.right, bottom: form.bottom, left: form.left })));
const valid = computed(() => [form.top, form.right, form.bottom, form.left].every((v) => Number.isFinite(v) && v >= 0) && (form.paper !== "custom" || (form.w >= 25 && form.h >= 25)));

watch(
  () => props.page.readout.value,
  (r) => {
    if (!r) return;
    const m = r.page.margins_mm;
    Object.assign(form, { paper: r.page.size, w: r.page.w_mm, h: r.page.h_mm, orientation: r.page.orientation, top: m.top, right: m.right, bottom: m.bottom, left: m.left, scope: "all" });
  },
  { immediate: true },
);

function pickPreset(id: string) {
  const p = PAGE_PRESETS.find((x) => x.id === id);
  if (!p) return;
  Object.assign(form, { paper: p.paper, orientation: p.orientation, ...p.marginsMm });
}

function num(e: Event): number {
  return Number.parseFloat((e.target as HTMLInputElement).value.replace(",", "."));
}

function setup(): DocxPageSetup {
  const size = form.paper === "custom" ? { custom: { wMm: Math.min(form.w, form.h), hMm: Math.max(form.w, form.h) } } : (form.paper as DocxPaperName);
  return {
    size,
    orientation: form.orientation,
    marginsMm: { top: form.top, right: form.right, bottom: form.bottom, left: form.left },
    section: form.scope === "current" ? { current: props.page.readout.value?.section ?? 1 } : "all",
  };
}

async function submit() {
  if (!valid.value || busy.value) return;
  busy.value = true;
  try {
    await props.page.apply(setup());
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <Dialog :open="page.dialogOpen.value" @update:open="(o: boolean) => !o && page.closeDialog()">
    <DialogContent :show-close="false" data-testid="word-page-setup" class="ao:max-w-md! ao:w-[calc(100vw-2rem)]! ao:gap-3! ao:p-5! ao:bg-card! ao:text-foreground!" @keydown.enter.prevent="submit">
      <div class="ao:flex ao:items-center ao:gap-2">
        <DialogTitle as="h2" class="ao:m-0! ao:text-base! ao:font-semibold!">{{ t("wpage_title") }}</DialogTitle>
        <HelpTip :text="t('wpage_help')" testid="word-page-setup-help" side="bottom" />
      </div>
      <DialogDescription class="ao:sr-only!">{{ t("wpage_title") }}</DialogDescription>

      <label class="wps-row">
        <span>{{ t("wpage_preset") }}</span>
        <span class="ao:flex ao:items-center ao:gap-1">
          <select :value="preset ?? 'custom'" data-testid="word-page-preset" @change="pickPreset(($event.target as HTMLSelectElement).value)">
            <option v-for="p in PAGE_PRESETS" :key="p.id" :value="p.id">{{ t(PRESET_LABEL[p.id]) }}</option>
            <option v-if="!preset" value="custom" disabled>{{ t("wpage_preset_custom") }}</option>
          </select>
          <HelpTip :text="t('wpage_congvan_tip')" testid="word-page-congvan-tip" side="right" />
        </span>
      </label>

      <label class="wps-row">
        <span>{{ t("wpage_paper") }}</span>
        <select v-model="form.paper" data-testid="word-page-paper">
          <option v-for="p in PAPERS" :key="p" :value="p">{{ p }}</option>
          <option value="custom">{{ t("wpage_paper_custom") }}</option>
        </select>
      </label>
      <div v-if="form.paper === 'custom'" class="wps-row" data-testid="word-page-custom">
        <span>{{ t("wpage_size_mm") }}</span>
        <span class="ao:flex ao:items-center ao:gap-1">
          <input type="number" min="25" step="0.1" :value="form.w" data-testid="word-page-w" @input="form.w = num($event)" />
          ×
          <input type="number" min="25" step="0.1" :value="form.h" data-testid="word-page-h" @input="form.h = num($event)" />
        </span>
      </div>

      <div class="wps-row">
        <span>{{ t("wpage_orientation") }}</span>
        <div class="wps-seg">
          <button v-for="o in (['portrait', 'landscape'] as const)" :key="o" type="button" :class="{ on: form.orientation === o }" :aria-pressed="form.orientation === o" :data-testid="`word-page-${o}`" @click="form.orientation = o">
            {{ t(o === "portrait" ? "wpage_portrait" : "wpage_landscape") }}
          </button>
        </div>
      </div>

      <div class="wps-row">
        <span>{{ t("wpage_margins") }}</span>
        <div class="wps-margins">
          <label v-for="[k, label] in MARGINS" :key="k">
            <span>{{ t(label) }}</span>
            <input type="number" min="0" step="0.1" :value="form[k]" :data-testid="`word-page-margin-${k}`" @input="form[k] = num($event)" />
          </label>
        </div>
      </div>

      <label v-if="sections > 1" class="wps-row">
        <span>{{ t("wpage_apply_to") }}</span>
        <select v-model="form.scope" data-testid="word-page-scope">
          <option value="all">{{ t("wpage_scope_all") }}</option>
          <option value="current">{{ t("wpage_scope_current") }}</option>
        </select>
      </label>

      <div class="ao:flex ao:justify-end ao:gap-2 ao:pt-1">
        <button type="button" class="wps-btn" data-testid="word-page-cancel" @click="page.closeDialog()">{{ t("sheet_pdf_cancel") }}</button>
        <button type="button" class="wps-btn primary" :disabled="!valid || busy" data-testid="word-page-apply" @click="submit">{{ t("wpage_apply") }}</button>
      </div>
    </DialogContent>
  </Dialog>
</template>

<style scoped>
.wps-row { display: flex; align-items: center; justify-content: space-between; gap: 12px; font-size: 13px; }
.wps-row select, .wps-row input, .wps-margins input { background: var(--ao-color-muted); border: 1px solid var(--ao-color-border); border-radius: 6px; padding: 3px 6px; font-size: 13px; color: var(--ao-color-foreground); }
.wps-row input[type="number"] { width: 72px; }
.wps-margins { display: grid; grid-template-columns: repeat(2, auto); gap: 6px 12px; }
.wps-margins label { display: flex; align-items: center; justify-content: space-between; gap: 6px; font-size: 13px; }
.wps-seg { display: inline-flex; border: 1px solid var(--ao-color-border); border-radius: 6px; overflow: hidden; }
.wps-seg button { padding: 3px 10px; font-size: 13px; color: var(--ao-color-muted-foreground); }
.wps-seg button.on { background: var(--ao-color-muted); color: var(--ao-color-foreground); }
.wps-btn { padding: 4px 14px; border-radius: 6px; border: 1px solid var(--ao-color-border); font-size: 13px; color: var(--ao-color-foreground); }
.wps-btn.primary { background: var(--ao-color-foreground); color: var(--ao-color-card); border-color: transparent; }
.wps-btn:disabled { opacity: 0.5; }
</style>
