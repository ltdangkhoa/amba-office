<script setup lang="ts">
import { computed, type HTMLAttributes } from "vue";
import {
  TooltipContent,
  type TooltipContentEmits,
  type TooltipContentProps,
  useForwardPropsEmits,
} from "reka-ui";
import { cn } from "../lib/cn";
import TooltipPortal from "./TooltipPortal.vue";

defineOptions({
  inheritAttrs: false,
});

const props = withDefaults(
  defineProps<TooltipContentProps & { class?: HTMLAttributes["class"] }>(),
  {
    sideOffset: 4,
  },
);

const emits = defineEmits<TooltipContentEmits>();

const delegatedProps = computed(() => {
  const { class: _, ...delegated } = props;
  return delegated;
});

const forwarded = useForwardPropsEmits(delegatedProps, emits);
</script>

<template>
  <TooltipPortal>
    <TooltipContent
      v-bind="{ ...forwarded, ...$attrs }"
      :class="
        cn(
          'ao:z-50 ao:overflow-hidden ao:rounded-md ao:bg-primary ao:px-3 ao:py-1.5 ao:text-xs ao:text-primary-foreground',
          props.class,
        )
      "
    >
      <slot />
    </TooltipContent>
  </TooltipPortal>
</template>
