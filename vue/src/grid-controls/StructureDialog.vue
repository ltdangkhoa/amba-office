<script setup lang="ts">
/**
 * Excel's "Insert" / "Delete" dialog for a selection that is not whole rows or columns: shift
 * cells right or down (insert), left or up (delete), entire row, entire column. Enter confirms,
 * Esc cancels. Mount it while the host's `structure.dialog` is set.
 */
import { computed, nextTick, onMounted, ref } from "vue";
import { HelpTip } from "../help-tip";
import { useOfficeI18n, type OfficeMessageKey } from "../i18n";
import type { StructureChoice, StructureChoiceLabelKey, StructureDialogPort } from "./gridControls";

const props = defineProps<{ structure: StructureDialogPort }>();
const emit = defineEmits<{
  /** The dialog closed (OK or Cancel): the host may focus its grid again. */
  (e: "done"): void;
}>();
const { t } = useOfficeI18n();
const box = ref<HTMLElement | null>(null);

const action = computed(() => props.structure.dialog.value?.action ?? "insert");
const title = computed(() => t(action.value === "insert" ? "structure_insert" : "structure_delete"));
const choice = computed<StructureChoice | undefined>({
  get: () => props.structure.dialog.value?.choice,
  set: (c) => {
    const d = props.structure.dialog.value;
    if (d && c) d.choice = c;
  },
});
const label = (k: StructureChoiceLabelKey) => t(k.replace(/^canvas_/, "") as OfficeMessageKey);

onMounted(() => nextTick(() => box.value?.querySelector<HTMLInputElement>("input:checked")?.focus()));

function confirm() {
  props.structure.confirm();
  emit("done");
}
function cancel() {
  props.structure.cancel();
  emit("done");
}
function onKey(e: KeyboardEvent) {
  e.stopPropagation();
  if (e.key === "Enter") {
    e.preventDefault();
    confirm();
  } else if (e.key === "Escape") {
    e.preventDefault();
    cancel();
  }
}

const BTN = "canvas-structure-btn ao:py-[2px] ao:px-[10px] ao:text-[12px] ao:border ao:rounded-[4px]";
</script>

<template>
  <div
    ref="box"
    class="canvas-structure-dialog ao:absolute ao:top-[40px] ao:left-1/2 ao:[transform:translateX(-50%)] ao:z-20 ao:flex ao:flex-col ao:gap-[6px] ao:min-w-[200px] ao:py-[10px] ao:px-[12px] ao:text-[13px] ao:bg-card ao:text-foreground ao:border ao:border-border ao:rounded-[6px] ao:[box-shadow:0_6px_20px_rgb(0_0_0/18%)]"
    role="dialog"
    :aria-label="title"
    data-testid="canvas-structure-dialog"
    @keydown="onKey"
  >
    <div class="ao:flex ao:items-center ao:gap-1 ao:font-medium">
      {{ title }}
      <HelpTip :text="t('structure_tip')" testid="canvas-structure-help" side="bottom" />
    </div>
    <label v-for="o in structure.dialogOptions.value" :key="o.choice" class="ao:flex ao:items-center ao:gap-2"
      ><input v-model="choice" type="radio" :value="o.choice" :data-testid="`canvas-structure-${o.choice}`" />{{ label(o.labelKey) }}</label
    >
    <div class="ao:flex ao:justify-end ao:gap-2 ao:pt-1">
      <button type="button" :class="[BTN, 'ao:border-border']" @click="cancel">{{ t("dialog_cancel") }}</button>
      <button type="button" :class="[BTN, 'primary ao:bg-primary ao:text-white ao:border-primary']" data-testid="canvas-structure-ok" @click="confirm">{{ t("dialog_ok") }}</button>
    </div>
  </div>
</template>
