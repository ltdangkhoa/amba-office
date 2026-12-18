<script setup lang="ts" generic="N extends NoteThread = NoteThread">
/**
 * What a grid draws over cells for cut, comment and link: the marching ants of a cut source, the
 * red corner of a cell with a note, and the note's small popover (under the pointer or on the
 * selected cell). A note an agent wrote or answered gets a small dot by its corner; the popover
 * shows the thread with the host's badge on the agent's entries, then the host's actions on the
 * note (`actions`). A resolved note has a muted grey corner and its popover shows the first
 * comment with a "Resolved" chip and the number of replies. Pure presentation: the host holds the
 * state and places the boxes in overlay pixels.
 */
import { computed } from "vue";
import { HelpTip } from "../help-tip";
import { Icon } from "../icon";
import { useOfficeI18n } from "../i18n";
import type { OverlayBox } from "../grid-controls/gridControls";
import type { NoteAction, NoteCorner, NotePopover, NoteThread } from "./notes";

const props = defineProps<{
  /** The boxes of a cut source (marching ants). */
  cut: OverlayBox[];
  corners: NoteCorner[];
  popover: NotePopover<N> | null;
  /** The grid's visible width: the popover opens to the left when it would not fit on the right. */
  viewWidth: number;
  /** The host's actions on the popover's note, shown as links under the thread. */
  actions?: NoteAction<N>[];
  /** The chip on an agent's entries, e.g. the agent's product name; defaults to "Agent". */
  agentBadge?: string;
  /** The [?] tip after the chip of an agent's first entry; none when not given. */
  agentTip?: string;
}>();
const { t } = useOfficeI18n();

const boxStyle = (b: OverlayBox) => ({ left: `${b.left}px`, top: `${b.top}px`, width: `${b.width}px`, height: `${b.height}px` });
const popoverStyle = computed(() => {
  const p = props.popover;
  if (!p) return {};
  return p.box.left + p.box.width + 250 > props.viewWidth
    ? { right: `${Math.max(0, props.viewWidth - p.box.left + 4)}px`, top: `${p.box.top}px` }
    : { left: `${p.box.left + p.box.width + 4}px`, top: `${p.box.top}px` };
});
const entries = computed(() => {
  const c = props.popover?.comment;
  return !c ? [] : c.done ? [c] : [c, ...c.replies];
});

const OVERLAY = "grid-overlay ao:absolute";
const CHIP = "ao:py-0 ao:px-[4px] ao:border ao:rounded-[4px]";
const CORNER = "ao:w-0 ao:h-0 ao:border-solid ao:[border-width:0_7px_7px_0]";
</script>

<template>
  <div
    v-for="(b, i) in cut"
    :key="`cut${i}`"
    :class="[OVERLAY, 'cut-ants ao:pointer-events-none ao:box-border ao:border-2 ao:border-dashed ao:border-primary ao:animate-marching-ants ao:bg-none']"
    data-testid="canvas-cut-ants"
    :style="boxStyle(b)"
  ></div>
  <template v-for="b in corners" :key="`note${b.key}`">
    <span
      :class="[
        OVERLAY,
        'note-corner ao:pointer-events-none',
        CORNER,
        b.done
          ? 'done ao:[border-color:transparent_var(--ao-color-muted-foreground)_transparent_transparent] ao:opacity-70'
          : 'ao:[border-color:transparent_var(--ao-color-destructive)_transparent_transparent]',
      ]"
      data-testid="canvas-note-corner"
      :data-agent="b.agent ? 'true' : undefined"
      :data-done="b.done ? 'true' : undefined"
      :style="{ left: `${b.left + b.width - 7}px`, top: `${b.top}px` }"
    ></span>
    <span
      v-if="b.agent"
      :class="[OVERLAY, 'note-agent-dot ao:pointer-events-none ao:w-[5px] ao:h-[5px] ao:rounded-[50%] ao:bg-agent']"
      data-testid="canvas-note-agent-badge"
      :style="{ left: `${b.left + b.width - 13}px`, top: `${b.top + 1}px` }"
    ></span>
  </template>
  <div
    v-if="popover"
    :class="[
      OVERLAY,
      'note-popover ao:z-6 ao:max-w-[240px] ao:py-[6px] ao:px-[8px] ao:text-[12px] ao:leading-[1.35] ao:text-foreground ao:bg-card ao:border ao:border-border ao:rounded-[6px] ao:[box-shadow:0_4px_14px_rgb(0_0_0/16%)]',
      popover.hovered ? 'live ao:pointer-events-auto' : 'ao:pointer-events-none',
    ]"
    data-testid="canvas-note-popover"
    :style="popoverStyle"
    @mousemove.stop
    @mousedown.stop
    @pointerdown.stop
    @click.stop
  >
    <div v-if="popover.comment.done" class="note-done-row ao:flex ao:items-center ao:gap-[6px] ao:mb-[4px] ao:text-muted-foreground" data-testid="canvas-note-popover-done">
      <span :class="['note-done ao:border-border', CHIP]">{{ t("note_done") }}</span>
      <span v-if="popover.comment.replies.length">{{ t("note_expand", { n: popover.comment.replies.length }) }}</span>
    </div>
    <div
      v-for="(e, i) in entries"
      :key="i"
      :class="['note-entry', popover.comment.done && 'muted ao:text-muted-foreground', i > 0 && 'ao:mt-[4px] ao:pt-[4px] ao:border-t ao:border-t-border']"
      data-testid="canvas-note-entry"
      :data-agent="e.byAgent ? 'true' : undefined"
    >
      <div v-if="e.author" class="note-author ao:flex ao:items-center ao:gap-[4px] ao:font-semibold ao:mb-[2px]">
        <span class="ao:truncate">{{ e.author }}</span>
        <span v-if="e.byAgent" :class="['note-agent-chip ao:flex-none ao:text-[12px] ao:font-medium ao:text-agent ao:border-agent', CHIP]" data-testid="canvas-note-agent-chip">{{ agentBadge ?? t("note_agent_badge") }}</span>
        <HelpTip v-if="e.byAgent && i === 0 && agentTip" :text="agentTip" testid="canvas-note-agent-help" side="right" />
      </div>
      <div class="note-text ao:whitespace-pre-wrap ao:[overflow-wrap:anywhere]">{{ e.text }}</div>
    </div>
    <div v-if="actions?.length" class="note-actions ao:flex ao:flex-wrap ao:gap-[8px] ao:mt-[6px]">
      <button
        v-for="a in actions"
        :key="a.id"
        type="button"
        class="note-link ao:text-[12px] ao:text-primary ao:hover:underline"
        :data-testid="`canvas-note-${a.id}`"
        :title="a.title"
        :disabled="a.disabled"
        @click="a.run(popover.comment)"
      ><Icon v-if="a.icon" :icon="a.icon" />{{ a.label }}</button>
    </div>
  </div>
</template>
