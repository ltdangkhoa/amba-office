<script setup lang="ts">
/**
 * A small [?] that holds an explanation instead of a label on the page. Hover or keyboard focus
 * shows the text; a tap toggles it on touch screens, where there is no hover. Screen readers get
 * the text through `aria-describedby` whether the tip is open or not.
 */
import { ref, useId } from "vue";
import { Icon } from "../icon";
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from "../tooltip";
import { useOfficeI18n } from "../i18n";

const props = withDefaults(
  defineProps<{
    /** Plain text; a line break starts a new line in the tip. */
    text: string;
    /** The button's accessible name; defaults to "More info" in the active locale. */
    label?: string;
    icon?: string;
    testid?: string;
    side?: "top" | "right" | "bottom" | "left";
    /** Extra classes of the tip, e.g. a higher z-index above a menu or tree layer. */
    contentClass?: string;
  }>(),
  { label: undefined, icon: "mdi:help-circle-outline", testid: "help-tip", side: "top", contentClass: "" },
);
const { t } = useOfficeI18n();

const open = ref(false);
const descId = `help-tip-${useId()}`;
let lastPointer = "";

function onClick(event: MouseEvent) {
  // A mouse already opened the tip on hover: keep it open. Touch, pen and keyboard toggle it.
  if (lastPointer === "mouse" && event.detail > 0) open.value = true;
  else open.value = !open.value;
  lastPointer = "";
}
</script>

<template>
  <span class="ao:inline-flex ao:items-center ao:align-middle">
    <TooltipProvider :delay-duration="150">
      <Tooltip v-model:open="open" disable-closing-trigger>
        <TooltipTrigger as-child>
          <button
            type="button"
            class="ao:inline-flex ao:h-4 ao:w-4 ao:shrink-0 ao:items-center ao:justify-center ao:rounded-full ao:text-muted-foreground/80 ao:hover:text-foreground ao:focus-visible:outline-hidden ao:focus-visible:ring-2 ao:focus-visible:ring-ring"
            :aria-label="props.label ?? t('help_tip_label')"
            :aria-describedby="descId"
            :data-testid="testid"
            :data-help="text"
            @pointerdown="lastPointer = ($event as PointerEvent).pointerType ?? ''"
            @click.stop.prevent="onClick"
          >
            <Icon :icon="icon" class="ao:h-3.5 ao:w-3.5" aria-hidden="true" />
          </button>
        </TooltipTrigger>
        <TooltipContent
          :side="side"
          :class="['ao:max-w-[280px] ao:whitespace-pre-line ao:border ao:border-border ao:bg-popover ao:text-popover-foreground ao:text-xs ao:leading-relaxed ao:shadow-md', contentClass]"
          :data-testid="`${testid}-content`"
        >{{ text }}</TooltipContent>
      </Tooltip>
    </TooltipProvider>
    <span :id="descId" class="ao:sr-only">{{ text }}</span>
  </span>
</template>
