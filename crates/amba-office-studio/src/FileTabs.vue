<script setup lang="ts">
/** The open files. A click shows one, the × closes it. */
import { Icon } from "amba-office-vue";
import { activeId, closeFile, files } from "./host/files";
import { t } from "./i18n";
</script>

<template>
  <nav class="file-tabs" :aria-label="t('open_files')">
    <div v-for="f in files" :key="f.id" class="file-tab" :class="{ active: f.id === activeId, gone: f.state === 'gone' }" data-testid="studio-file-tab">
      <button type="button" class="file-name" :aria-current="f.id === activeId ? 'page' : undefined" :title="`${f.folder}/${f.name}`" @click="activeId = f.id">
        <Icon v-if="f.details.password" icon="mdi:lock-outline" width="13" class="file-lock" role="img" :aria-label="t('has_password')" :title="t('has_password')" data-testid="studio-file-lock" />{{ f.name }}
      </button>
      <button type="button" class="file-close" :aria-label="t('close_file', { name: f.name })" data-testid="studio-file-close" @click="closeFile(f.id)">
        <Icon icon="mdi:close" width="14" aria-hidden="true" />
      </button>
    </div>
  </nav>
</template>
