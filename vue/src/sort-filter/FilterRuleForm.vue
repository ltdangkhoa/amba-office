<script setup lang="ts">
/**
 * "Number filters…" / "Date filters…" / "Text filters…" in the filter popover: a kind of rule
 * (conditions, between two values, top 10, above/below average, or a date bucket; a text has
 * conditions only), and for conditions one or two comparisons joined by
 * And/Or. OK emits the rule (custom, top 10 or dynamic); Back returns to the checklist. The
 * draft and the rule come from the host's `model` (for example amba-office-render's `filterRule`).
 */
import { computed, nextTick, onMounted, ref } from "vue";
import { Icon } from "../icon";
import { useOfficeI18n } from "../i18n";
import { ruleLabel, type FilterColumn, type FilterModeOption, type FilterOpOption, type FilterRule, type FilterRuleKind, type FilterRuleModel } from "./sortFilter";

const props = defineProps<{ kind: FilterRuleKind; model: FilterRuleModel; column?: FilterColumn | null }>();
const emit = defineEmits<{
  (e: "apply", rule: FilterRule): void;
  (e: "back"): void;
  (e: "cancel"): void;
}>();

const { t } = useOfficeI18n();
const draft = ref(props.model.draft(props.kind, props.column));
const form = ref<HTMLElement | null>(null);
const modes = computed(() => ({ number: props.model.numberModes, date: props.model.dateModes, text: [] })[props.kind]);
const ops = computed(() => ({ number: props.model.numberOps, date: props.model.dateOps, text: props.model.textOps ?? [] })[props.kind]);
const rule = computed(() => props.model.ruleOf(props.kind, draft.value));
/** A number is typed as text: a number field reads the signs of the browser, not those of the person. */
const inputType = computed(() => (props.kind === "date" ? "date" : "text"));
const label = (o: FilterModeOption | FilterOpOption) => t(ruleLabel(o.key), "params" in o ? o.params : undefined);

function ok() {
  if (rule.value) emit("apply", rule.value);
}

function onKey(e: KeyboardEvent) {
  if (e.key === "Enter" && (e.target as HTMLElement).tagName !== "SELECT") {
    e.preventDefault();
    ok();
  } else if (e.key === "Escape") {
    e.preventDefault();
    emit("cancel");
  }
}

onMounted(() => nextTick(() => form.value?.querySelector("select")?.focus({ preventScroll: true })));

const FIELD = "fr-field ao:min-w-0 ao:py-[3px] ao:px-[4px] ao:text-[12px] ao:text-foreground ao:bg-card ao:border ao:border-border ao:rounded-[4px] ao:disabled:opacity-50";
const ROW = "fr-row ao:flex ao:gap-[4px]";
/** A comparison: its value goes below the operator where the two do not fit side by side. */
const COND = `${ROW} ao:flex-wrap`;
/** As wide as its longest text, in any language, and never wider than the form. */
const OP = "op ao:flex-initial ao:max-w-full";
/** Takes the rest of the line. A date needs more room than a number. */
const val = computed(() => `val ao:grow ao:shrink ${props.kind === "date" ? "ao:basis-[108px]" : "ao:basis-[72px]"}`);
const JOIN = "ao:flex ao:items-center ao:gap-[4px]";
const BTN = "fr-btn ao:py-[2px] ao:px-[12px] ao:text-[12px] ao:border ao:rounded-[4px] ao:disabled:opacity-50";
const BTN_REST = "ao:border-border";
const BTN_PRIMARY = "primary ao:bg-primary ao:text-white ao:border-primary";
</script>

<template>
  <div ref="form" class="fr ao:flex ao:flex-col ao:gap-[6px] ao:bg-card" data-testid="canvas-filter-rule" :data-kind="kind" @keydown="onKey">
    <button
      type="button"
      class="fr-back ao:flex ao:items-center ao:gap-[4px] ao:py-[2px] ao:px-[4px] ao:text-[12px] ao:text-left ao:rounded-[4px] ao:hover:bg-muted"
      data-testid="canvas-filter-rule-back"
      @click="emit('back')"
    >
      <Icon icon="mdi:chevron-left" width="16" /><span>{{ t("filter_rule_back") }}</span>
    </button>
    <label v-if="modes.length" class="fr-label ao:flex ao:flex-col ao:gap-[2px] ao:text-[12px]">
      <span>{{ t("filter_rule_mode") }}</span>
      <select v-model="draft.mode" :class="FIELD" data-testid="canvas-filter-rule-mode">
        <option v-for="m in modes" :key="m.mode" :value="m.mode">{{ label(m) }}</option>
      </select>
    </label>
    <template v-if="draft.mode === 'custom'">
      <div :class="COND">
        <select v-model="draft.conds[0].op" :class="[FIELD, OP]" data-testid="canvas-filter-rule-op1" :aria-label="t('filter_rule_op')">
          <option v-for="o in ops" :key="o.op" :value="o.op">{{ label(o) }}</option>
        </select>
        <input
          v-model="draft.conds[0].val"
          :type="inputType"
          :inputmode="kind === 'number' ? 'decimal' : undefined"
          :class="[FIELD, val]"
          data-testid="canvas-filter-rule-val1"
          :aria-label="t('filter_rule_value')"
          :placeholder="t('filter_rule_value')"
        />
      </div>
      <div class="fr-join ao:flex ao:gap-[12px] ao:text-[12px]" role="radiogroup">
        <label :class="JOIN"><input v-model="draft.and" type="radio" :value="true" data-testid="canvas-filter-rule-and" />{{ t("filter_rule_and") }}</label>
        <label :class="JOIN"><input v-model="draft.and" type="radio" :value="false" data-testid="canvas-filter-rule-or" />{{ t("filter_rule_or") }}</label>
      </div>
      <div :class="COND">
        <select v-model="draft.conds[1].op" :class="[FIELD, OP]" data-testid="canvas-filter-rule-op2" :aria-label="t('filter_rule_op')">
          <option value="">{{ t("filter_rule_none") }}</option>
          <option v-for="o in ops" :key="o.op" :value="o.op">{{ label(o) }}</option>
        </select>
        <input
          v-model="draft.conds[1].val"
          :type="inputType"
          :inputmode="kind === 'number' ? 'decimal' : undefined"
          :class="[FIELD, val]"
          data-testid="canvas-filter-rule-val2"
          :aria-label="t('filter_rule_value')"
          :disabled="!draft.conds[1].op"
        />
      </div>
    </template>
    <div v-else-if="draft.mode === 'between'" :class="[COND, 'ao:items-center']">
      <input
        v-model="draft.conds[0].val"
        :type="inputType"
        :inputmode="kind === 'number' ? 'decimal' : undefined"
        :class="[FIELD, val]"
        data-testid="canvas-filter-rule-from"
        :aria-label="t('filter_rule_from')"
        :placeholder="t('filter_rule_from')"
      />
      <input
        v-model="draft.conds[1].val"
        :type="inputType"
        :inputmode="kind === 'number' ? 'decimal' : undefined"
        :class="[FIELD, val]"
        data-testid="canvas-filter-rule-to"
        :aria-label="t('filter_rule_to')"
        :placeholder="t('filter_rule_to')"
      />
    </div>
    <div v-else-if="draft.mode === 'top10'" :class="ROW">
      <select v-model="draft.top" :class="FIELD" data-testid="canvas-filter-rule-top" :aria-label="t('filter_mode_top10')">
        <option :value="true">{{ t("filter_top") }}</option>
        <option :value="false">{{ t("filter_bottom") }}</option>
      </select>
      <input v-model="draft.n" type="number" min="1" max="500" :class="[FIELD, 'n ao:flex-auto']" data-testid="canvas-filter-rule-n" :aria-label="t('filter_rule_value')" />
      <select v-model="draft.percent" :class="FIELD" data-testid="canvas-filter-rule-percent" :aria-label="t('filter_mode_top10')">
        <option :value="false">{{ t("filter_items") }}</option>
        <option :value="true">%</option>
      </select>
    </div>
    <p v-if="kind === 'text'" class="fr-hint ao:m-0 ao:text-[12px] ao:text-muted-foreground">{{ t("filter_rule_wildcards") }}</p>
    <div class="fr-buttons ao:flex ao:justify-end ao:gap-[6px] ao:pt-[4px]">
      <button type="button" :class="[BTN, BTN_REST]" data-testid="canvas-filter-rule-cancel" @click="emit('cancel')">{{ t("filter_cancel") }}</button>
      <button type="button" :class="[BTN, BTN_PRIMARY]" data-testid="canvas-filter-rule-ok" :disabled="!rule" @click="ok">{{ t("filter_ok") }}</button>
    </div>
  </div>
</template>
