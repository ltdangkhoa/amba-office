<script setup lang="ts">
/** The window: open and save a copy, language and theme, the open files, and one pane each. */
import { HelpTip, provideOfficeI18n } from "amba-office-vue";
import { computed, onMounted, ref, useTemplateRef, watch } from "vue";
import FileTabs from "./FileTabs.vue";
import { author, AUTHOR_LENGTH } from "./host/author";
import { commands } from "./host/commands";
import { activeFile, activeId, files, notice, openFiles, saveCopy, start, started } from "./host/files";
import { isDocument, paneOf } from "./host/panes";
import { theme, THEMES } from "./host/theme";
import { chooseLanguage, errorText, language, LANGUAGES, officeTexts, t, type Language } from "./i18n";

provideOfficeI18n(language, officeTexts);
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

const state = computed(() => {
  const file = activeFile.value;
  if (!file) return null;
  if (file.gone) return { text: t("file_missing"), tip: t("file_gone", { name: file.name }), warn: true };
  // Nothing of it is shown, so there is nothing to say about its changes. A text that waits is said all the same.
  if (file.unread && !file.unsaved) return null;
  if (file.readOnly) return { text: t("read_only"), tip: t(file.readOnly === "format" ? "read_only_format_tip" : "read_only_disk_tip") };
  // The document editors show what was not saved, and only they know when it is dropped.
  if (file.unsaved && isDocument(file)) return null;
  if (file.unsaved) return { text: t("not_saved"), tip: t("not_saved_tip"), warn: true };
  if (file.saving) return { text: t("saving"), tip: t("saving_tip") };
  return { text: t("saved"), tip: t(isDocument(file) ? "saved_typing_tip" : "saved_tip") };
});

const about = useTemplateRef<HTMLDialogElement>("about");
const licences = ref<{ name: string; text: string }[]>([]);
async function showAbout() {
  about.value?.showModal();
  if (licences.value.length) return;
  try {
    licences.value = await commands.licences();
  } catch (e) {
    licences.value = [];
    notice.value = { text: errorText(e), warn: true };
  }
}
</script>

<template>
  <header class="bar">
    <button type="button" class="button primary" :disabled="asking || !started" data-testid="studio-open" @click="ask(openFiles)">{{ t("open") }}</button>
    <button type="button" class="button" :disabled="asking || !activeFile || activeFile.unread" data-testid="studio-save-copy" @click="activeFile && ask(() => saveCopy(activeFile!.id))">
      {{ t("save_copy") }}
    </button>
    <span v-if="state" class="state" :class="{ warn: state.warn }" role="status" data-testid="studio-state">{{ state.text }}<HelpTip :text="state.tip" side="bottom" /></span>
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
    <component :is="paneOf(f)" v-for="f in files" :key="f.id" :file="f" :shown="f.id === activeId" />
    <div v-if="!files.length" class="empty">
      <p>{{ t("empty_line") }} <HelpTip :text="t('empty_tip')" /></p>
      <button type="button" class="button primary" :disabled="asking || !started" @click="ask(openFiles)">{{ t("open") }}</button>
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
