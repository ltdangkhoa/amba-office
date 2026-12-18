<script setup lang="ts">
import { computed, type HTMLAttributes } from "vue";
import {
  SwitchRoot,
  type SwitchRootEmits,
  type SwitchRootProps,
  SwitchThumb,
  useForwardPropsEmits,
} from "reka-ui";
import { cn } from "../lib/cn";

interface Props extends /* @vue-ignore */ SwitchRootProps {
  checked?: boolean;
  class?: HTMLAttributes["class"];
}

const props = defineProps<Props>();
const emits = defineEmits<
  SwitchRootEmits & {
    "update:checked": [value: boolean];
  }
>();

const modelValue = computed({
  get() {
    if (props.checked !== undefined) return props.checked;
    return props.modelValue;
  },
  set(val) {
    emits("update:modelValue", val as boolean);
    emits("update:checked", val as boolean);
  },
});

const delegatedProps = computed(() => {
  const { class: _, checked: __, modelValue: ___, ...delegated } = props;
  return delegated;
});

const forwarded = useForwardPropsEmits(delegatedProps, emits);
</script>

<template>
  <SwitchRoot
    v-model="modelValue"
    v-bind="forwarded"
    :class="
      cn(
        'ao:peer ao:inline-flex ao:h-5 ao:w-9 ao:shrink-0 ao:cursor-pointer ao:items-center ao:rounded-full ao:border-2 ao:border-transparent ao:shadow-sm ao:transition-colors ao:focus-visible:outline-hidden ao:focus-visible:ring-2 ao:focus-visible:ring-ring ao:focus-visible:ring-offset-2 ao:focus-visible:ring-offset-background ao:disabled:cursor-not-allowed ao:disabled:opacity-50 ao:data-[state=checked]:bg-primary ao:data-[state=unchecked]:bg-input',
        props.class,
      )
    "
  >
    <SwitchThumb
      :class="
        cn(
          'ao:pointer-events-none ao:block ao:h-4 ao:w-4 ao:rounded-full ao:bg-background ao:shadow-lg ao:ring-0 ao:transition-transform ao:data-[state=checked]:translate-x-4 ao:data-[state=unchecked]:translate-x-0',
        )
      "
    />
  </SwitchRoot>
</template>
