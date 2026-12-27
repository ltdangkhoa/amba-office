<script setup lang="ts">
/**
 * One spreadsheet, Word document or slide deck: a file path in, an editor out. It opens the file through the plugin
 * `tauri-plugin-amba-office`, saves every change into it, and frees it when it goes. Ask `canClose()` before it goes: a text
 * that is still typed is saved then.
 */
import { languageOf, numbersOf, type NumberLocale, type OfficeLocale } from "amba-office-render";
import { computed, getCurrentInstance, onBeforeUnmount, onUnmounted, ref, shallowRef, useTemplateRef, watch, type Component } from "vue";
import type { OfficeView } from "../document/viewer";
import { HelpTip } from "../help-tip";
import { provideOfficeI18n } from "../i18n";
import { commands } from "./commands";
import { useDarkMode } from "./darkMode";
import { usePluginFonts } from "./fonts";
import { createOffice, type Office } from "./office";
import type { OfficeEvents, OfficeProps } from "./officeProps";
import { detailsOf, stateOf, type OfficeState } from "./officeState";
import type { OfficeFile, OfficeNotice } from "./openFile";
import { loadPane } from "./panes";
import { listenToFiles, openPath } from "./shownFiles";
import { isOfficeError, useWords } from "./words";

const props = withDefaults(defineProps<OfficeProps>(), { shown: true, settings: "amba_office" });
const emit = defineEmits<OfficeEvents>();

usePluginFonts();

const root = useTemplateRef<HTMLElement>("root");
const dark = useDarkMode(root);

// ─── Language and signs ───
const usual = shallowRef<OfficeLocale>();
async function readUsual() {
  if (props.locale !== undefined || usual.value !== undefined) return;
  usual.value = await commands.locale().catch(() => "en-US");
}
const signs = (locale: OfficeLocale | undefined): NumberLocale => (typeof locale === "object" ? locale.numbers : numbersOf(locale));
const language = computed(() => props.language ?? (props.locale === undefined ? navigator.language : languageOf(props.locale)));
const locale = computed(() => ({ language: language.value, numbers: signs(props.locale ?? usual.value) }));
watch(() => props.locale, readUsual);
const words = useWords(() => language.value, () => props.text);
provideOfficeI18n(words.language, () => ({ [words.language.value]: words.texts.value.parts ?? {} }));

// ─── The file ───
const notice = ref<OfficeNotice | null>(null);
/** The open file and its editor. */
const current = shallowRef<{ office: Office; pane: Component } | null>(null);
/** Why there is none. */
const failure = shallowRef<{ error: unknown } | null>(null);
const failureText = computed(() => failure.value && words.errorText(failure.value.error));
let gone = false;
/** Counts the files asked for: only the newest is shown. */
let asked = 0;
/** What the props said when the last one was. */
let opened: { path?: string; id?: string } = {};

/** As the editor shown has it: the prop waits until what is typed is saved. */
const viewer = shallowRef(props.viewer);
const viewOnly = () => !!props.readOnly || !!viewer.value;

const context = getCurrentInstance()?.appContext;
const start = (file: OfficeFile) =>
  createOffice({
    context,
    file,
    startAt: props.startAt,
    words,
    locale,
    dark,
    author: () => props.author,
    app: () => props.app ?? {},
    toolbar: () => props.toolbar ?? {},
    settings: props.settings,
    debug: props.debug,
    viewer: () => viewer.value,
    notice: (n) => (notice.value = n),
    failed: (message, code) => emit("error", { message, code }),
    attention: () => emit("attention"),
  });

async function open() {
  const mine = ++asked;
  opened = { path: props.path, id: props.file?.id };
  failure.value = notice.value = null;
  // A file that the app has opened is ours from now on, whatever comes next.
  let office = props.file ? start(props.file) : null;
  try {
    await Promise.all([listenToFiles(), words.ready, readUsual()]);
    if (!office) {
      const { path } = props;
      if (path === undefined || mine !== asked || gone) return;
      office = start(await openPath(path));
    }
    const pane = await loadPane(office.file);
    if (mine === asked && !gone) {
      office.file.viewOnly = viewOnly();
      office.markPassword();
      return void (current.value = { office, pane });
    }
  } catch (error) {
    if (mine === asked && !gone) {
      failure.value = { error };
      emit("error", { message: words.errorText(error), code: isOfficeError(error) ? error.code : undefined });
    }
  }
  void office?.leave();
}
void open();

/** Counts the changes of the props: only the newest is carried out. */
let turn = 0;
/** The editor with something that is not saved, for which a change waits. */
const waitsFor = shallowRef<Office | null>(null);

/**
 * Brings the editor to what the props say now. Another file, a lock and a change of `viewer` come after what is typed is
 * saved. While that cannot be, all of it waits: `readOnly` that comes with another file is meant for that one.
 */
async function follow() {
  const mine = ++turn;
  waitsFor.value = null;
  const office = current.value?.office;
  const other = () => props.path !== opened.path || props.file?.id !== opened.id;
  const locks = office && !office.file.viewOnly && (props.readOnly || props.viewer);
  if (office && (other() || locks || !!props.viewer !== !!viewer.value)) {
    const saved = await office.canClose();
    if (mine !== turn || gone) return;
    if (!saved) return void (waitsFor.value = office);
  }
  viewer.value = props.viewer;
  if (!other()) return void (office && (office.file.viewOnly = viewOnly()));
  current.value = null;
  void office?.leave();
  await open();
}
watch([() => props.path, () => props.file?.id, () => !!props.readOnly, () => props.viewer], follow);
// Saved, sent or given up.
watch(
  () => !!waitsFor.value?.waiting(),
  (on) => !on && waitsFor.value && follow(),
);

onBeforeUnmount(() => (gone = true));
// After its editor, which may still write.
onUnmounted(() => void current.value?.office.leave());

// ─── What the app hears ───
const state = computed<OfficeState>(() => (current.value ? stateOf(current.value.office.file) : failure.value ? "unread" : "opening"));
const details = computed(() => detailsOf(state.value, current.value?.office.file ?? null, words));
watch([state, () => JSON.stringify(details.value)], () => emit("state", state.value, details.value), { immediate: true });

const pane = useTemplateRef<{ focus(): void; view: OfficeView | null }>("pane");
const view = computed(() => pane.value?.view ?? null);
watch(view, (now, _, onGone) => {
  emit("view", now);
  if (now) onGone(now.onChange(() => emit("view", now)));
});
defineExpose({
  /** Saves what is typed. False when something is left that would be lost; the editor then says what. */
  canClose: async (): Promise<boolean> => (await current.value?.office.canClose()) ?? true,
  /** Asks where to, and saves a copy with everything typed so far. The name of the copy; null when there is none. */
  saveCopy: async (): Promise<string | null> => (await current.value?.office.saveCopy()) ?? null,
  /** Puts the keys into the file. */
  focus: () => pane.value?.focus(),
  /** Zoom, pages (sheets, slides) and find of the file shown; null while none is. */
  get view(): OfficeView | null {
    return view.value;
  },
});
</script>

<template>
  <div
    ref="root"
    class="office-editor"
    :class="{ away: !shown }"
    :inert="!shown"
    :aria-hidden="!shown"
    data-testid="studio-pane"
    :data-id="current?.office.file.id ?? file?.id"
  >
    <div v-if="notice" class="office-notice" :class="{ warn: notice.warn }" role="status" data-testid="office-notice">
      <span>{{ notice.text }}<HelpTip v-if="notice.tip" :text="notice.tip" side="bottom" /></span>
      <button type="button" class="office-button" data-testid="office-notice-close" @click="notice = null">{{ words.t("close") }}</button>
    </div>
    <component :is="current.pane" v-if="current" ref="pane" :key="`${current.office.file.id} ${!!viewer}`" :office="current.office" :shown="shown" />
    <div v-else class="office-pane">
      <p v-if="failureText" class="pane-state" role="alert">{{ failureText }}</p>
    </div>
  </div>
</template>
