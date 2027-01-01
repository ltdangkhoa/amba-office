<script setup lang="ts">
/** The form of one rule: what it tests, its cells, its look. OK gives the change; a rule that is there says only what differs. */
import {
  COND_AVERAGES,
  COND_LOOKS,
  COND_OPERATORS,
  COND_PERIODS,
  COND_POINT_KINDS,
  COND_TEXT_OPERATORS,
  COND_TYPES,
  condDraftOf,
  condKindOf,
  ICON_SETS,
  newCondDraft,
  paintsItself,
  setIconSet,
  setScaleSize,
  type CondFormatChange,
  type CondStyle,
} from "amba-office-render";
import { computed, nextTick, onMounted, ref } from "vue";
import { useOfficeI18n, type OfficeMessageKey } from "../../i18n";
import { Icon } from "../../icon";
import CondColor from "./CondColor.vue";
import type { CondFormStart } from "./condFormat";
import { pointKey, typeKey } from "./condFormat";
import CondIcons from "./CondIcons.vue";
import CondPreview from "./CondPreview.vue";

const props = defineProps<{ start: CondFormStart }>();
const emit = defineEmits<{ (e: "save", change: CondFormatChange): void; (e: "cancel"): void }>();
const { t } = useOfficeI18n();

const { rule } = props.start;
const draft = ref((rule && condDraftOf(rule.kind)) || newCondDraft(props.start.type));
const range = ref(props.start.range);
const stop = ref(rule?.stopIfTrue ?? false);
const look = ref<CondStyle>({ ...(rule?.style ?? COND_LOOKS[0]) });
const before = JSON.stringify([condKindOf(draft.value), look.value]);
const box = ref<HTMLElement | null>(null);

const kind = computed(() => condKindOf(draft.value));
const paints = computed(() => !!kind.value && paintsItself(kind.value));
const two = computed(() => draft.value.operator === "between" || draft.value.operator === "notBetween");
/** The rows of thresholds of the kind that is chosen. */
const points = computed(() => (["scale", "bar", "icons"].includes(draft.value.type) ? draft.value.points[draft.value.type as "scale" | "bar" | "icons"] : []));
const pointKinds = (i: number) => {
  // An end of a scale or bar is the lowest or highest value; an icon is not measured by either.
  if (draft.value.type === "icons") return COND_POINT_KINDS.filter((k) => k !== "min" && k !== "max");
  const last = i === points.value.length - 1;
  return COND_POINT_KINDS.filter((k) => (k !== "min" || i === 0) && (k !== "max" || last));
};
const plain = computed(() => !(look.value.fill || look.value.fontColor || look.value.bold || look.value.italic || look.value.underline || look.value.strike));
const ready = computed(() => !!kind.value && !!range.value.trim() && (paints.value || !plain.value));
const same = (a: CondStyle, b: CondStyle) => JSON.stringify(a) === JSON.stringify(b);
const averageKey = (a: string): [OfficeMessageKey, Record<string, string>?] => {
  const n = /\d$/.exec(a)?.[0];
  return n ? [`cf_average_${a.slice(0, -1)}N` as OfficeMessageKey, { n }] : [`cf_average_${a}` as OfficeMessageKey];
};

const TOGGLES = [
  ["bold", "mdi:format-bold", "cf_bold"],
  ["italic", "mdi:format-italic", "cf_italic"],
  ["underline", "mdi:format-underline", "cf_underline"],
  ["strike", "mdi:format-strikethrough-variant", "cf_strike"],
] as const;

function ok() {
  if (!ready.value || !kind.value) return;
  const style = paints.value ? undefined : { ...look.value };
  const stopIfTrue = stop.value && !paints.value;
  if (!rule) return emit("save", { change: "add", range: range.value, rule: kind.value, style, stopIfTrue });
  const [oldKind, oldLook] = JSON.parse(before) as [unknown, CondStyle];
  const change: CondFormatChange = { change: "set", at: rule.at };
  if (range.value.trim() !== rule.range) change.range = range.value;
  if (JSON.stringify(kind.value) !== JSON.stringify(oldKind)) change.rule = kind.value;
  if (style && (!rule.style || !same(style, oldLook))) change.style = style;
  if (stopIfTrue !== rule.stopIfTrue) change.stopIfTrue = stopIfTrue;
  if (Object.keys(change).length === 2) return emit("cancel");
  emit("save", change);
}
function onKey(e: KeyboardEvent) {
  if (e.key !== "Enter" || e.target instanceof HTMLButtonElement || e.target instanceof HTMLSelectElement || e.isComposing) return;
  e.preventDefault();
  ok();
}
onMounted(() => nextTick(() => (box.value?.querySelector<HTMLElement>("[data-first]") ?? box.value?.querySelector<HTMLElement>("select"))?.focus({ preventScroll: true })));

const ROW = "ao:flex ao:items-center ao:gap-2 ao:flex-wrap";
const NAME = "ao:w-20 ao:shrink-0";
const FIELD = "ao:flex-1 ao:min-w-[80px] ao:py-[2px] ao:px-[4px] ao:text-[13px] ao:text-foreground ao:bg-card ao:border ao:border-border ao:rounded-[4px]";
const BTN = "ao:py-[2px] ao:px-[10px] ao:text-[12px] ao:border ao:rounded-[4px] ao:disabled:opacity-50";
</script>

<template>
  <div ref="box" class="ao:flex ao:flex-col ao:gap-[8px]" data-testid="canvas-cf-form" @keydown="onKey">
    <label :class="ROW">
      <span :class="NAME">{{ t("cf_rule") }}</span>
      <select v-model="draft.type" :class="FIELD" data-testid="canvas-cf-type">
        <option v-for="x in COND_TYPES" :key="x" :value="x">{{ t(typeKey(x)) }}</option>
      </select>
    </label>

    <div v-if="draft.type === 'value'" :class="ROW">
      <select v-model="draft.operator" :class="FIELD" :aria-label="t('cf_compare')" data-testid="canvas-cf-operator">
        <option v-for="x in COND_OPERATORS" :key="x" :value="x">{{ t(`cf_op_${x}`) }}</option>
      </select>
      <input v-model="draft.a" data-first type="text" :class="FIELD" :aria-label="t(two ? 'cf_from' : 'cf_value')" :placeholder="t(two ? 'cf_from' : 'cf_value')" data-testid="canvas-cf-a" />
      <input v-if="two" v-model="draft.b" type="text" :class="FIELD" :aria-label="t('cf_to')" :placeholder="t('cf_to')" data-testid="canvas-cf-b" />
    </div>
    <div v-else-if="draft.type === 'text'" :class="ROW">
      <select v-model="draft.textOperator" :class="FIELD" :aria-label="t('cf_compare')" data-testid="canvas-cf-text-operator">
        <option v-for="x in COND_TEXT_OPERATORS" :key="x" :value="x">{{ t(`cf_text_${x}`) }}</option>
      </select>
      <input v-model="draft.text" data-first type="text" :class="FIELD" :aria-label="t('cf_text')" :placeholder="t('cf_text')" data-testid="canvas-cf-text" />
    </div>
    <select v-else-if="draft.type === 'date'" v-model="draft.period" data-first :class="FIELD" :aria-label="t('cf_type_date')" data-testid="canvas-cf-period">
      <option v-for="x in COND_PERIODS" :key="x" :value="x">{{ t(`cf_period_${x}`) }}</option>
    </select>
    <select v-else-if="draft.type === 'duplicates' || draft.type === 'blanks' || draft.type === 'errors'" v-model="draft.not" data-first :class="FIELD" :aria-label="t(typeKey(draft.type))" data-testid="canvas-cf-not">
      <option :value="false">{{ t(draft.type === "duplicates" ? "cf_duplicate" : draft.type === "blanks" ? "cf_blank" : "cf_error") }}</option>
      <option :value="true">{{ t(draft.type === "duplicates" ? "cf_unique" : draft.type === "blanks" ? "cf_not_blank" : "cf_not_error") }}</option>
    </select>
    <div v-else-if="draft.type === 'rank'" :class="ROW">
      <select v-model="draft.bottom" :class="FIELD" :aria-label="t('cf_type_rank')" data-testid="canvas-cf-bottom">
        <option :value="false">{{ t("cf_top") }}</option>
        <option :value="true">{{ t("cf_bottom") }}</option>
      </select>
      <input v-model="draft.rank" data-first type="text" inputmode="numeric" :class="FIELD" :aria-label="t('cf_value')" data-testid="canvas-cf-rank" />
      <select v-model="draft.percent" :class="FIELD" :aria-label="t('cf_unit')" data-testid="canvas-cf-percent">
        <option :value="false">{{ t("cf_items") }}</option>
        <option :value="true">%</option>
      </select>
    </div>
    <select v-else-if="draft.type === 'average'" v-model="draft.average" data-first :class="FIELD" :aria-label="t('cf_type_average')" data-testid="canvas-cf-average">
      <option v-for="x in COND_AVERAGES" :key="x" :value="x">{{ t(...averageKey(x)) }}</option>
    </select>
    <label v-else-if="draft.type === 'formula'" :class="ROW">
      <span :class="NAME">{{ t("cf_formula") }}</span>
      <input v-model="draft.formula" data-first type="text" spellcheck="false" :class="FIELD" placeholder="=$B1>100" data-testid="canvas-cf-formula" />
    </label>

    <template v-if="points.length">
      <div v-if="draft.type === 'scale'" :class="ROW">
        <label v-for="n in [2, 3] as const" :key="n" class="ao:flex ao:items-center ao:gap-[4px]">
          <input type="radio" name="cf-size" :checked="points.length === n" :data-testid="`canvas-cf-size-${n}`" @change="setScaleSize(draft, n)" />{{ t("cf_colors", { n }) }}
        </label>
      </div>
      <div v-if="draft.type === 'icons'" class="ao:flex ao:flex-wrap ao:gap-[4px]" role="radiogroup" :aria-label="t('cf_type_icons')">
        <button
          v-for="[name] in ICON_SETS"
          :key="name"
          type="button"
          role="radio"
          :aria-checked="draft.iconSet === name"
          :aria-label="name"
          class="ao:p-[3px] ao:border ao:rounded-[4px] ao:hover:bg-muted"
          :class="draft.iconSet === name ? 'ao:border-primary ao:bg-muted' : 'ao:border-border'"
          :data-testid="`canvas-cf-icons-${name}`"
          @click="setIconSet(draft, name)"
        >
          <CondIcons :set="name" :reverse="draft.reverse" />
        </button>
      </div>
      <!-- The lowest icon has no threshold of its own: it is what the others leave. -->
      <div v-for="(p, i) in points" v-show="draft.type !== 'icons' || i > 0" :key="i" :class="ROW" role="group" data-testid="canvas-cf-point">
        <span v-if="draft.type === 'icons'" class="ao:w-20 ao:shrink-0">{{ t("cf_icon_from", { n: i + 1 }) }}</span>
        <CondColor v-if="draft.type === 'scale'" v-model="draft.scaleColors[i]" :label="t('cf_color')" :testid="`canvas-cf-color-${i}`" />
        <select v-model="p.kind" :class="FIELD" :aria-label="t('cf_measure')" data-testid="canvas-cf-point-kind">
          <option v-for="k in pointKinds(i)" :key="k" :value="k">{{ t(pointKey(k)) }}</option>
        </select>
        <input v-if="p.kind !== 'min' && p.kind !== 'max'" v-model="p.val" type="text" :class="FIELD" :aria-label="t('cf_value')" data-testid="canvas-cf-point-value" />
        <span v-else class="ao:flex-1 ao:min-w-[80px]"></span>
      </div>
      <div v-if="draft.type !== 'scale'" :class="ROW">
        <CondColor v-if="draft.type === 'bar'" v-model="draft.barColor as string" :label="t('cf_color')" testid="canvas-cf-bar-color">{{ t("cf_color") }}</CondColor>
        <label v-else class="ao:flex ao:items-center ao:gap-[4px]"><input v-model="draft.reverse" type="checkbox" data-testid="canvas-cf-reverse" />{{ t("cf_reverse") }}</label>
        <label class="ao:flex ao:items-center ao:gap-[4px]"><input v-model="draft.showValue" type="checkbox" data-testid="canvas-cf-show-value" />{{ t("cf_show_value") }}</label>
      </div>
    </template>

    <template v-if="!points.length">
      <div :class="ROW" role="radiogroup" :aria-label="t('cf_look')">
        <span :class="NAME">{{ t("cf_look") }}</span>
        <button v-for="(s, i) in COND_LOOKS" :key="i" type="button" role="radio" :aria-checked="same(s, look)" :aria-label="t('cf_look_n', { n: i + 1 })" class="ao:rounded-[3px]" :class="same(s, look) && 'ao:outline-2 ao:outline-primary ao:outline-offset-1'" :data-testid="`canvas-cf-look-${i}`" @click="look = { ...s }">
          <CondPreview :look="s" />
        </button>
      </div>
      <div :class="ROW">
        <span :class="NAME"></span>
        <CondColor v-model="look.fill" :label="t('cf_fill')" :none-label="t('cf_no_fill')" testid="canvas-cf-fill">{{ t("cf_fill") }}</CondColor>
        <CondColor v-model="look.fontColor" :label="t('cf_ink')" :none-label="t('cf_no_ink')" testid="canvas-cf-ink">{{ t("cf_ink") }}</CondColor>
        <button v-for="[key, icon, label] in TOGGLES" :key="key" type="button" :aria-pressed="look[key]" :aria-label="t(label)" :title="t(label)" class="ao:p-[3px] ao:rounded-[4px] ao:hover:bg-muted" :class="look[key] && 'ao:bg-muted ao:text-primary'" :data-testid="`canvas-cf-${key}`" @click="look[key] = !look[key]">
          <Icon :icon="icon" width="16" />
        </button>
      </div>
    </template>

    <label :class="ROW">
      <span :class="NAME">{{ t("cf_range") }}</span>
      <input v-model="range" type="text" spellcheck="false" :class="FIELD" data-testid="canvas-cf-range" />
    </label>
    <div :class="[ROW, 'ao:justify-end ao:pt-1']">
      <label v-if="!points.length" class="ao:flex ao:items-center ao:gap-[4px] ao:mr-auto"><input v-model="stop" type="checkbox" data-testid="canvas-cf-stop" />{{ t("cf_stop") }}</label>
      <CondPreview v-else class="ao:mr-auto" :kind="kind" :look="null" />
      <button type="button" :class="[BTN, 'ao:border-border']" data-testid="canvas-cf-cancel" @click="emit('cancel')">{{ t("filter_cancel") }}</button>
      <button type="button" :class="[BTN, 'primary ao:bg-primary ao:text-white ao:border-primary']" :disabled="!ready" data-testid="canvas-cf-ok" @click="ok">{{ t("filter_ok") }}</button>
    </div>
  </div>
</template>
