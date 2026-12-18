<script setup lang="ts">
import type { TeleportProps } from "vue";

interface Props {
  to?: TeleportProps["to"];
  disabled?: boolean;
}

withDefaults(defineProps<Props>(), {
  to: "body",
  disabled: false,
});
</script>

<template>
  <Teleport :to="to" :disabled="disabled">
    <slot />
  </Teleport>
</template>
