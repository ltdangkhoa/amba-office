<script setup lang="ts">
/**
 * The name manager: the defined names of the workbook with what they stand for, and the form of a new or changed one.
 * Mount it while the host's `names.open` is set. Esc leaves the form, then closes.
 */
import { canBeName, type NameItem } from "amba-office-render";
import { computed, nextTick, onMounted, ref } from "vue";
import { HelpTip } from "../../help-tip";
import { useOfficeI18n } from "../../i18n";
import { Icon } from "../../icon";
import type { NameManagerPort } from "./nameManager";

const props = defineProps<{ names: NameManagerPort; disabled?: boolean }>();
const emit = defineEmits<{
  /** The dialog closed: the host may focus its grid again. */
  (e: "done"): void;
}>();
const { t } = useOfficeI18n();
const box = ref<HTMLElement | null>(null);
const nameField = ref<HTMLInputElement | null>(null);
const list = computed(() => props.names.names.value ?? []);

/** The form: `was` is the name that is changed, null for a new one. */
const form = ref<{ was: NameItem | null; name: string; sheet: string | null; refersTo: string } | null>(null);
const busy = ref(false);
const off = computed(() => busy.value || props.disabled);
const ready = computed(() => !off.value && !!form.value && canBeName(form.value.name) && !!form.value.refersTo.trim());

function edit(was: NameItem | null) {
  form.value = was ? { was, name: was.name, sheet: was.sheet, refersTo: was.refersTo } : { was, name: "", sheet: null, refersTo: props.names.selected() };
  void nextTick(() => nameField.value?.focus());
}
function back() {
  form.value = null;
  void nextTick(() => box.value?.focus({ preventScroll: true }));
}
async function write(change: Parameters<NameManagerPort["change"]>[0]): Promise<boolean> {
  if (off.value) return false;
  busy.value = true;
  try {
    return await props.names.change(change);
  } finally {
    busy.value = false;
  }
}
async function save() {
  const f = form.value;
  if (!f || !ready.value) return;
  const name = f.name.trim();
  const refersTo = f.refersTo.trim();
  const on = props.names.sheet();
  if (f.was && f.was.name === name && f.was.refersTo === refersTo) return back();
  if (await write(f.was ? { change: "edit", name: f.was.name, sheet: f.was.sheet, to: name, refersTo, on } : { change: "add", name, sheet: f.sheet, refersTo, on })) back();
}
function close() {
  props.names.close();
  emit("done");
}
function go(name: NameItem) {
  props.names.go(name);
  close();
}
function onKey(e: KeyboardEvent) {
  e.stopPropagation();
  if (e.isComposing) return;
  if (e.key === "Escape") {
    e.preventDefault();
    if (form.value) back();
    else close();
  } else if (e.key === "Enter" && e.target instanceof HTMLInputElement) {
    e.preventDefault();
    void save();
  }
}
onMounted(() => nextTick(() => box.value?.focus({ preventScroll: true })));

const ROW = "ao:flex ao:items-center ao:gap-2 ao:flex-wrap";
const NAME = "ao:w-20 ao:shrink-0";
const FIELD = "ao:flex-1 ao:min-w-[80px] ao:py-[2px] ao:px-[4px] ao:text-[13px] ao:text-foreground ao:bg-card ao:border ao:border-border ao:rounded-[4px]";
const ACT = "ao:flex ao:shrink-0 ao:p-[3px] ao:rounded-[4px] ao:hover:bg-muted ao:disabled:opacity-40";
const BTN = "ao:py-[2px] ao:px-[10px] ao:text-[12px] ao:border ao:rounded-[4px] ao:disabled:opacity-50";
</script>

<template>
  <div
    ref="box"
    tabindex="-1"
    class="canvas-nm-dialog ao:absolute ao:top-[40px] ao:right-[24px] ao:z-20 ao:flex ao:flex-col ao:gap-[8px] ao:w-[440px] ao:max-w-[94%] ao:max-h-[80%] ao:overflow-y-auto ao:py-[10px] ao:px-[12px] ao:text-[13px] ao:outline-none ao:bg-card ao:text-foreground ao:border ao:border-border ao:rounded-[6px] ao:[box-shadow:0_6px_20px_rgb(0_0_0/18%)]"
    role="dialog"
    :aria-label="t('nm_title')"
    data-testid="canvas-nm-dialog"
    @keydown="onKey"
  >
    <div class="ao:flex ao:items-center ao:gap-1 ao:font-medium">
      {{ t(form ? (form.was ? "nm_edit_name" : "nm_new") : "nm_title") }}
      <HelpTip :text="t('nm_tip')" testid="canvas-nm-help" side="bottom" />
      <button v-if="!form" type="button" :class="[ACT, 'ao:ml-auto']" :aria-label="t('cf_close')" data-testid="canvas-nm-close" @click="close"><Icon icon="mdi:close" width="16" /></button>
    </div>

    <template v-if="form">
      <label :class="ROW">
        <span :class="NAME">{{ t("nm_name") }}</span>
        <input ref="nameField" v-model="form.name" type="text" maxlength="255" spellcheck="false" autocomplete="off" :class="FIELD" data-testid="canvas-nm-name" />
      </label>
      <label :class="ROW">
        <span :class="NAME">{{ t("nm_refers") }}</span>
        <input v-model="form.refersTo" type="text" spellcheck="false" autocomplete="off" :class="FIELD" data-testid="canvas-nm-refers" />
      </label>
      <label :class="ROW">
        <span :class="NAME">{{ t("nm_scope") }}</span>
        <select v-model="form.sheet" :class="FIELD" :disabled="!!form.was" data-testid="canvas-nm-scope">
          <option :value="null">{{ t("nm_workbook") }}</option>
          <option v-for="s in names.sheets()" :key="s" :value="s">{{ s }}</option>
        </select>
      </label>
      <p v-if="form.name.trim() && !canBeName(form.name)" class="ao:m-0 ao:text-[12px] ao:text-muted-foreground" role="status" data-testid="canvas-nm-bad">{{ t("nm_bad") }}</p>
      <div :class="[ROW, 'ao:justify-end ao:pt-1']">
        <button type="button" :class="[BTN, 'ao:border-border']" data-testid="canvas-nm-cancel" @click="back">{{ t("filter_cancel") }}</button>
        <button type="button" :class="[BTN, 'primary ao:bg-primary ao:text-white ao:border-primary']" :disabled="!ready" data-testid="canvas-nm-ok" @click="save">{{ t("filter_ok") }}</button>
      </div>
    </template>

    <template v-else>
      <p v-if="names.failed.value && !list.length" role="alert" class="ao:m-0">{{ t("nm_failed") }}</p>
      <p v-else-if="names.names.value && !list.length" class="ao:m-0 ao:text-muted-foreground" data-testid="canvas-nm-none">{{ t("nm_none") }}</p>
      <ul v-else class="ao:flex ao:flex-col ao:m-0 ao:p-0 ao:list-none" :aria-busy="!names.names.value">
        <li v-for="n in list" :key="`${n.sheet ?? ''}!${n.name}`" class="ao:flex ao:items-center ao:gap-2 ao:py-[5px] ao:border-t ao:border-border ao:first:border-t-0" data-testid="canvas-nm-item" :data-name="n.name">
          <span class="ao:flex-1 ao:min-w-0">
            <span class="ao:block ao:truncate" :title="n.name">{{ n.name }}</span>
            <span class="ao:block ao:truncate ao:text-[12px] ao:text-muted-foreground" :title="n.refersTo">{{ n.refersTo }}<template v-if="n.sheet !== null"> · {{ n.sheet }}</template></span>
          </span>
          <button type="button" :class="ACT" :disabled="!n.target" :aria-label="t('nm_go')" :title="t('nm_go')" data-testid="canvas-nm-go" @click="go(n)"><Icon icon="mdi:arrow-right" width="16" /></button>
          <button type="button" :class="ACT" :disabled="off" :aria-label="t('cf_edit')" :title="t('cf_edit')" data-testid="canvas-nm-edit" @click="edit(n)"><Icon icon="mdi:pencil-outline" width="16" /></button>
          <button type="button" :class="ACT" :disabled="off" :aria-label="t('cf_delete')" :title="t('cf_delete')" data-testid="canvas-nm-delete" @click="write({ change: 'delete', name: n.name, sheet: n.sheet })"><Icon icon="mdi:delete-outline" width="16" /></button>
        </li>
      </ul>
      <div class="ao:flex ao:gap-2">
        <button type="button" :class="[BTN, 'ao:border-border']" :disabled="off" data-testid="canvas-nm-new" @click="edit(null)">{{ t("nm_new") }}</button>
      </div>
    </template>
  </div>
</template>
