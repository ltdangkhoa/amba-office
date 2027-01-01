<script setup lang="ts">
/**
 * Conditional formats: the rules of the sheet in the order in which they count (moved, changed, taken away),
 * or the form of one. Mount it while the host's `cond.view` is set. Esc closes it.
 */
import { condDraftOf, type CondRule } from "amba-office-render";
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { HelpTip } from "../../help-tip";
import { useOfficeI18n } from "../../i18n";
import { Icon } from "../../icon";
import { condWords, type CondFormatPort } from "./condFormat";
import CondFormatForm from "./CondFormatForm.vue";
import CondPreview from "./CondPreview.vue";

const props = defineProps<{ cond: CondFormatPort; disabled?: boolean }>();
const emit = defineEmits<{
  /** The dialog closed: the host may focus its grid again. */
  (e: "done"): void;
}>();
const { t } = useOfficeI18n();
const box = ref<HTMLElement | null>(null);
const rules = computed(() => props.cond.rules.value ?? []);
/** One write at a time: the places of the rules are others after it. */
const busy = ref(false);
const off = computed(() => busy.value || props.disabled);

async function write(change: Parameters<CondFormatPort["change"]>[0]) {
  if (off.value) return;
  busy.value = true;
  try {
    await props.cond.change(change);
  } finally {
    busy.value = false;
  }
}
function move(i: number, by: 1 | -1) {
  const order = rules.value.map((r) => r.at);
  [order[i], order[i + by]] = [order[i + by], order[i]];
  void write({ change: "order", order });
}
function close() {
  props.cond.close();
  emit("done");
}
async function leaveForm(run: () => void | Promise<void>) {
  await run();
  if (!props.cond.view.value) emit("done");
}
function onKey(e: KeyboardEvent) {
  e.stopPropagation();
  if (e.key !== "Escape") return;
  e.preventDefault();
  if (props.cond.view.value === "form") void leaveForm(props.cond.back);
  else close();
}
const focusList = () => nextTick(() => props.cond.view.value === "rules" && box.value?.focus({ preventScroll: true }));
onMounted(focusList);
watch(() => props.cond.view.value, focusList);

const editable = (r: CondRule) => condDraftOf(r.kind) !== null;
const ACT = "ao:flex ao:shrink-0 ao:p-[3px] ao:rounded-[4px] ao:hover:bg-muted ao:disabled:opacity-40";
const BTN = "ao:py-[2px] ao:px-[10px] ao:text-[12px] ao:border ao:border-border ao:rounded-[4px] ao:disabled:opacity-50";
</script>

<template>
  <div
    ref="box"
    tabindex="-1"
    class="canvas-cf-dialog ao:absolute ao:top-[40px] ao:right-[24px] ao:z-20 ao:flex ao:flex-col ao:gap-[8px] ao:w-[440px] ao:max-w-[94%] ao:max-h-[80%] ao:overflow-y-auto ao:py-[10px] ao:px-[12px] ao:text-[13px] ao:outline-none ao:bg-card ao:text-foreground ao:border ao:border-border ao:rounded-[6px] ao:[box-shadow:0_6px_20px_rgb(0_0_0/18%)]"
    role="dialog"
    :aria-label="t('cf_title')"
    data-testid="canvas-cf-dialog"
    @keydown="onKey"
  >
    <div class="ao:flex ao:items-center ao:gap-1 ao:font-medium">
      {{ t(cond.view.value === "rules" ? "cf_title" : cond.form.value?.rule ? "cf_edit_rule" : "cf_new_rule") }}
      <HelpTip :text="t('cf_tip')" testid="canvas-cf-help" side="bottom" />
      <button v-if="cond.view.value === 'rules'" type="button" :class="[ACT, 'ao:ml-auto']" :aria-label="t('cf_close')" data-testid="canvas-cf-close" @click="close"><Icon icon="mdi:close" width="16" /></button>
    </div>

    <CondFormatForm v-if="cond.view.value === 'form' && cond.form.value" :start="cond.form.value" @save="(c) => leaveForm(() => cond.save(c))" @cancel="leaveForm(cond.back)" />

    <template v-else>
      <p v-if="cond.failed.value" role="alert" class="ao:m-0">{{ t("cf_failed") }}</p>
      <p v-else-if="cond.rules.value && !rules.length" class="ao:m-0 ao:text-muted-foreground" data-testid="canvas-cf-none">{{ t("cf_none") }}</p>
      <ol v-else class="ao:flex ao:flex-col ao:m-0 ao:p-0 ao:list-none" :aria-busy="!cond.rules.value">
        <li v-for="(r, i) in rules" :key="`${r.at.block}:${r.at.rule}`" class="ao:flex ao:items-center ao:gap-2 ao:py-[5px] ao:border-t ao:border-border ao:first:border-t-0" data-testid="canvas-cf-rule" :data-range="r.range">
          <CondPreview :kind="r.kind" :look="r.style" />
          <span class="ao:flex-1 ao:min-w-0">
            <span class="ao:block ao:truncate" :title="condWords(r.kind, t)">{{ condWords(r.kind, t) }}</span>
            <span class="ao:block ao:truncate ao:text-[12px] ao:text-muted-foreground" :title="r.range">{{ r.range }}<template v-if="r.stopIfTrue"> · {{ t("cf_stops") }}</template><template v-if="!r.shown"> · {{ t("cf_not_shown") }}</template></span>
          </span>
          <button type="button" :class="ACT" :disabled="off || i === 0" :aria-label="t('cf_up')" :title="t('cf_up')" data-testid="canvas-cf-up" @click="move(i, -1)"><Icon icon="mdi:chevron-up" width="16" /></button>
          <button type="button" :class="ACT" :disabled="off || i === rules.length - 1" :aria-label="t('cf_down')" :title="t('cf_down')" data-testid="canvas-cf-down" @click="move(i, 1)"><Icon icon="mdi:chevron-down" width="16" /></button>
          <button type="button" :class="ACT" :disabled="off || !editable(r)" :aria-label="t('cf_edit')" :title="t('cf_edit')" data-testid="canvas-cf-edit" @click="cond.edit(r)"><Icon icon="mdi:pencil-outline" width="16" /></button>
          <button type="button" :class="ACT" :disabled="off" :aria-label="t('cf_delete')" :title="t('cf_delete')" data-testid="canvas-cf-delete" @click="write({ change: 'delete', at: r.at })"><Icon icon="mdi:delete-outline" width="16" /></button>
        </li>
      </ol>
      <div class="ao:flex ao:gap-2">
        <button type="button" :class="BTN" :disabled="off" data-testid="canvas-cf-new" @click="cond.edit(null)">{{ t("cf_new_rule") }}</button>
        <button v-if="rules.length" type="button" :class="BTN" :disabled="off" data-testid="canvas-cf-clear" @click="write({ change: 'clear' })">{{ t("cf_clear_sheet") }}</button>
      </div>
    </template>
  </div>
</template>
