<script setup lang="ts">
/** The window: open and save a copy, language and theme, the open files, and one editor each. */
import { HelpTip, provideOfficeI18n } from "amba-office-vue";
import { fontLicences, OfficeEditor } from "amba-office-vue/tauri";
import { useWords } from "amba-office-vue/tauri/internal";
import { computed, onMounted, ref, useTemplateRef, watch } from "vue";
import FileTabs from "./FileTabs.vue";
import NewFileMenu from "./NewFileMenu.vue";
import { author, AUTHOR_LENGTH, signature } from "./host/author";
import { activeFile, activeId, app, debug, files, newFile, notice, openFiles, saveCopy, sayError, setEditor, start, started, viewers } from "./host/files";
import { theme, THEMES } from "./host/theme";
import { chooseLanguage, language, LANGUAGES, locale, t, type Language } from "./i18n";

// The tips of the window are parts of the package.
const words = useWords(() => language.value, () => undefined);
provideOfficeI18n(words.language, () => ({ [words.language.value]: words.texts.value.parts ?? {} }));
onMounted(start);

/** One dialog at a time. */
const asking = ref(false);
async function ask(action: () => Promise<void>) {
  if (asking.value) return;
  asking.value = true;
  try {
    await action();
  } finally {
    asking.value = false;
  }
}

/** The window takes the page's title. */
watch(activeFile, (file) => (document.title = file?.name ?? "Office Studio"), { immediate: true });
watch(language, (code) => (document.documentElement.lang = code), { immediate: true });

const NEW_FORMATS = ["xlsx", "docx", "pptx"] as const;

const state = computed(() => {
  const file = activeFile.value;
  if (!file?.details.text) return null;
  // The document editors show what was not saved, and only they know when it is dropped.
  if (file.state === "not-saved" && ["docx", "doc", "pptx", "ppt"].includes(file.format)) return null;
  return file.details;
});

const about = useTemplateRef<HTMLDialogElement>("about");
const licences = ref<{ name: string; text: string }[]>([]);
async function showAbout() {
  about.value?.showModal();
  if (licences.value.length) return;
  try {
    licences.value = await fontLicences();
  } catch (e) {
    licences.value = [];
    await sayError(e);
  }
}
</script>

<template>
  <header class="bar">
    <button type="button" class="button primary" :disabled="asking || !started" data-testid="studio-open" @click="ask(openFiles)">{{ t("open") }}</button>
    <NewFileMenu :disabled="asking || !started" @make="(format) => ask(() => newFile(format))" />
    <button type="button" class="button" :disabled="asking || !activeFile || activeFile.details.unread" data-testid="studio-save-copy" @click="activeFile && ask(() => saveCopy(activeFile!.id))">
      {{ t("save_copy") }}
    </button>
    <span v-if="state" class="state" :class="{ warn: state.warn }" role="status" data-testid="studio-state">{{ state.text }}<HelpTip v-if="state.tip" :text="state.tip" side="bottom" /></span>
    <span class="grow"></span>
    <input v-model="author" class="button author" type="text" :maxlength="AUTHOR_LENGTH" :placeholder="t('author_default')" :aria-label="t('author')" data-testid="studio-author" />
    <HelpTip :text="`${t('author')}. ${t('author_tip', { name: t('author_default') })}`" side="bottom" />
    <select class="button" :aria-label="t('language')" :title="t('language')" :value="language" data-testid="studio-language" @change="chooseLanguage(($event.target as HTMLSelectElement).value as Language)">
      <option v-for="l in LANGUAGES" :key="l.code" :value="l.code">{{ l.name }}</option>
    </select>
    <select v-model="theme" class="button" :aria-label="t('theme')" :title="t('theme')" data-testid="studio-theme">
      <option v-for="name in THEMES" :key="name" :value="name">{{ t(`theme_${name}`) }}</option>
    </select>
    <button type="button" class="button" data-testid="studio-about" @click="showAbout">{{ t("about") }}</button>
  </header>
  <FileTabs v-if="files.length" />
  <div v-if="notice" class="notice" :class="{ warn: notice.warn }" role="status" data-testid="studio-notice">
    <span>{{ notice.text }}<HelpTip v-if="notice.tip" :text="notice.tip" side="bottom" data-testid="studio-notice-tip" /></span>
    <button type="button" class="button" @click="notice = null">{{ t("close") }}</button>
  </div>
  <main class="panes">
    <OfficeEditor
      v-for="f in files"
      :key="f.id"
      :ref="(editor) => setEditor(f.id, editor as InstanceType<typeof OfficeEditor> | null)"
      :file="f"
      :start-at="f.startAt"
      :shown="f.id === activeId"
      :author="signature"
      :language="language"
      :locale="locale"
      :app="app"
      settings="studio"
      :debug="debug"
      :viewer="viewers.get(f.id)"
      @state="(state, details) => Object.assign(f, { state, details })"
      @attention="activeId = f.id"
    />
    <div v-if="!files.length" class="empty">
      <p>{{ t("empty_line") }} <HelpTip :text="t('empty_tip')" /></p>
      <p class="choices">
        <button type="button" class="button primary" :disabled="asking || !started" @click="ask(openFiles)">{{ t("open") }}</button>
        <button v-for="format in NEW_FORMATS" :key="format" type="button" class="button" :disabled="asking || !started" :data-testid="`studio-empty-new-${format}`" @click="ask(() => newFile(format))">{{ t(`new_${format}_name`) }}</button>
      </p>
    </div>
  </main>
  <dialog ref="about" class="about" :aria-label="t('about')">
    <p>{{ t("about_text") }}</p>
    <h2>{{ t("about_fonts") }}</h2>
    <details v-for="l in licences" :key="l.name">
      <summary>{{ l.name }}</summary>
      <pre>{{ l.text }}</pre>
    </details>
    <form method="dialog"><button class="button primary">{{ t("close") }}</button></form>
  </dialog>
</template>
