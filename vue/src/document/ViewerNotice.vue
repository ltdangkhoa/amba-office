<script setup lang="ts">
/** A sentence over the top of the pages or slides, for an editor without a bar to say it in. It moves nothing. */
defineProps<{ text: string }>();
</script>

<template>
  <div class="viewer-notice"><p role="status" data-testid="viewer-notice">{{ text }}</p></div>
</template>

<style scoped>
.viewer-notice {
  position: relative;
  z-index: 5;
  flex: none;
  height: 0;
  pointer-events: none;
}

.viewer-notice > p {
  position: absolute;
  top: 8px;
  left: 50%;
  transform: translateX(-50%);
  max-width: calc(100% - 40px);
  margin: 0;
  padding: 2px 10px;
  border: 1px solid var(--ao-color-border);
  border-radius: 6px;
  background: var(--ao-color-card);
  color: var(--ao-color-warning);
  font-size: 12px;
}
</style>
