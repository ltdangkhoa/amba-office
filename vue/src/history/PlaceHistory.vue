<script setup lang="ts" generic="E extends PlaceHistoryEntry = PlaceHistoryEntry">
/**
 * The history box of one place in a file (a cell, a Word paragraph, a slide shape): the recorded
 * writes that changed it, newest first, each with who (named by the host's `actor`, with its
 * badge), when, why (the reason given) and old → new, or for a shape what moved, resized or
 * changed fill. A write the host can still undo has "Undo this change" when `canUndo` is set.
 * Esc or × closes it. Each row's hover repeats the full line. Pure presentation: the host reads
 * the history and holds the box.
 */
import { computed, nextTick, onMounted, ref } from "vue";
import { HelpTip } from "../help-tip";
import { Icon } from "../icon";
import { useOfficeI18n } from "../i18n";
import type { HostActor } from "../lib/hostAction";
import type { PlaceHistoryActor, PlaceHistoryBox, PlaceHistoryEntry } from "./history";

const props = defineProps<{
  box: PlaceHistoryBox<E>;
  /** The heading; defaults to "History of {a1}". */
  title?: string;
  /** The [?] text; defaults to a generic explanation. */
  tip?: string;
  /** The text with no entry; defaults to "No recorded change to this cell yet." */
  empty?: string;
  /** Rows with `undo` offer "Undo this change". */
  canUndo?: boolean;
  /** Names each entry's author; by default "You" for an owner, the source's label or "Agent" for an agent. */
  actor?: PlaceHistoryActor<E>;
}>();
const emit = defineEmits<{ (e: "close"): void; (e: "undo", entry: E): void }>();
const { t, locale } = useOfficeI18n();
const root = ref<HTMLElement | null>(null);
onMounted(() => void nextTick(() => root.value?.focus({ preventScroll: true })));

const entries = computed(() => props.box.history?.entries ?? []);
const heading = computed(() => props.title ?? t("history_title", { cell: props.box.a1 }));

function defaultActor(e: PlaceHistoryEntry): HostActor {
  if (e.writer === "owner" || e.writer === "user") return { kind: "user", name: t("history_you"), reason: e.reason };
  if (e.writer === "agent") return { kind: "agent", name: e.source?.label || t("history_agent"), reason: e.reason };
  return { kind: e.writer, name: e.source?.label || t("history_other"), reason: e.reason };
}
const actorOf = (e: E): HostActor => (props.actor ? props.actor(e) : defaultActor(e));
function when(at: string): string {
  const d = new Date(at);
  if (Number.isNaN(d.getTime())) return "";
  try {
    return d.toLocaleString(locale.value, { day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit" });
  } catch {
    return d.toISOString().slice(0, 16).replace("T", " ");
  }
}
const shown = (v: string) => v || "∅";
/** A shape's change without new text: what changed instead of old → new. */
const summary = (e: E) =>
  e.changes && !e.changes.includes("text") && !e.changes.includes("added")
    ? e.changes.map((c) => t(c === "moved" ? "history_moved" : c === "resized" ? "history_resized" : "history_fill")).join(" · ")
    : "";
const change = (e: E) => summary(e) || `${shown(e.oldText)} → ${shown(e.newText)}`;
const line = (e: E) => {
  const a = actorOf(e);
  return [a.name, when(e.at), a.reason ? `“${a.reason}”` : "", change(e)].filter(Boolean).join(" · ");
};
const undoable = (e: E) => !!props.canUndo && !!e.undo && !!e.changes;

function onKey(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.preventDefault();
    e.stopPropagation();
    emit("close");
  }
}

const NOTE = "cell-history-note ao:m-0 ao:text-[12px] ao:text-muted-foreground";
</script>

<template>
  <div
    ref="root"
    class="cell-history ao:absolute ao:top-[40px] ao:right-[16px] ao:z-20 ao:flex ao:flex-col ao:gap-[6px] ao:w-[300px] ao:max-h-[60%] ao:py-[10px] ao:px-[12px] ao:text-[13px] ao:bg-card ao:text-foreground ao:border ao:border-border ao:rounded-[6px] ao:[box-shadow:0_6px_20px_rgb(0_0_0/18%)] ao:outline-none"
    role="dialog"
    tabindex="-1"
    :aria-label="heading"
    data-testid="cell-history"
    :data-cell="box.a1"
    @keydown="onKey"
    @mousedown.stop
    @pointerdown.stop
  >
    <div class="cell-history-head ao:flex ao:items-center ao:gap-[6px] ao:font-semibold">
      <Icon icon="mdi:history" class="cell-history-icon ao:text-muted-foreground" />
      <span class="cell-history-title ao:flex-1 ao:min-w-0 ao:truncate" data-testid="cell-history-title">{{ heading }}</span>
      <HelpTip :text="tip ?? t('history_tip')" testid="cell-history-help" side="bottom" />
      <button
        type="button"
        class="cell-history-close ao:inline-flex ao:p-[2px] ao:text-muted-foreground ao:rounded-[4px] ao:hover:text-foreground ao:hover:bg-muted"
        data-testid="cell-history-close"
        :aria-label="t('history_close')"
        @click="emit('close')"
      >
        <Icon icon="mdi:close" />
      </button>
    </div>
    <p v-if="box.loading && !box.history" :class="NOTE" data-testid="cell-history-loading">{{ t("history_loading") }}</p>
    <p v-else-if="box.failed" :class="NOTE" data-testid="cell-history-failed">{{ t("history_failed") }}</p>
    <p v-else-if="!entries.length" :class="NOTE" data-testid="cell-history-empty">{{ empty ?? t("history_empty") }}</p>
    <ol v-else class="cell-history-list ao:flex ao:flex-col ao:gap-[8px] ao:m-0 ao:p-0 ao:overflow-y-auto ao:list-none">
      <li
        v-for="e in entries"
        :key="e.revisionId"
        class="cell-history-entry ao:flex ao:flex-col ao:gap-[2px] ao:pb-[6px] ao:border-b ao:border-b-border ao:last:[border-bottom:0] ao:last:pb-0"
        data-testid="cell-history-entry"
        :data-writer="e.writer"
        :title="line(e)"
      >
        <div class="cell-history-meta ao:flex ao:justify-between ao:gap-[8px] ao:text-[12px]">
          <span class="cell-history-by">
            <span :class="['cell-history-who ao:font-semibold', e.writer, actorOf(e).kind === 'agent' && 'ao:text-primary']" data-testid="cell-history-who">{{ actorOf(e).name }}</span>
            <span v-if="actorOf(e).badge" class="cell-history-chip" data-testid="cell-history-chip">{{ actorOf(e).badge }}</span>
          </span>
          <span class="cell-history-when ao:text-muted-foreground" data-testid="cell-history-when">{{ when(e.at) }}</span>
        </div>
        <div v-if="actorOf(e).reason" class="cell-history-reason ao:text-[12px] ao:italic ao:text-muted-foreground" data-testid="cell-history-reason">{{ actorOf(e).reason }}</div>
        <div v-if="summary(e)" class="cell-history-change ao:flex ao:flex-wrap ao:gap-[4px] ao:tabular-nums ao:[overflow-wrap:anywhere]" data-testid="cell-history-summary">{{ summary(e) }}</div>
        <div v-else class="cell-history-change ao:flex ao:flex-wrap ao:gap-[4px] ao:tabular-nums ao:[overflow-wrap:anywhere]">
          <span class="old ao:text-muted-foreground ao:line-through" data-testid="cell-history-old">{{ shown(e.oldText) }}</span>
          <span aria-hidden="true">→</span>
          <span class="new" data-testid="cell-history-new">{{ shown(e.newText) }}</span>
        </div>
        <button v-if="undoable(e)" type="button" class="cell-history-undo" data-testid="cell-history-undo" :disabled="box.busy" @click="emit('undo', e)">
          <Icon icon="mdi:undo" />{{ t("history_undo") }}
        </button>
      </li>
    </ol>
    <p v-if="box.undoFailed" :class="NOTE" data-testid="cell-history-undo-failed" :title="box.undoError">{{ t("history_undo_failed") }}</p>
    <p v-if="box.history?.truncated" :class="NOTE" data-testid="cell-history-truncated">{{ t("history_truncated") }}</p>
  </div>
</template>
