<script setup lang="ts" generic="N extends NoteThread = NoteThread">
/**
 * The small box of a cell's Comment and Link: a note's text, or a link's address (a web address or
 * a place in the file such as `Sheet2!A1`; the [?] tip says so). Enter saves a link, ⌘/Ctrl+Enter
 * saves a note, Esc cancels; Delete / Remove appear for an existing note or link. An existing note
 * shows its thread (an agent's entries carry the host's badge) and a reply field. Resolve / Reopen
 * mark the note done; a resolved note shows a "Resolved" chip with its thread collapsed and no
 * reply field, except for a typed reply, which can be sent once the note is reopened. Mount it while
 * the host's box is open. `typing` tells the fields after every input, and another `dialog` object
 * starts them anew, with its `typed`: so the host keeps what is typed for one cell while the box
 * shows another.
 */
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { HelpTip } from "../help-tip";
import { useOfficeI18n } from "../i18n";
import type { NoteDialogState, NoteThread, NoteTyped } from "./notes";

const props = defineProps<{
  dialog: NoteDialogState<N>;
  /** The name of the box's cell for the title, e.g. "B2": where it writes, not the cell selected meanwhile. */
  cell: string;
  /** The chip on an agent's entries, e.g. the agent's product name; defaults to "Agent". */
  agentBadge?: string;
}>();
const emit = defineEmits<{
  (e: "save-comment", text: string): void;
  (e: "delete-comment"): void;
  (e: "reply", text: string): void;
  (e: "resolve", done: boolean): void;
  (e: "save-link", address: string): void;
  (e: "remove-link"): void;
  (e: "cancel"): void;
  (e: "typing", typed: NoteTyped): void;
}>();
const { t } = useOfficeI18n();
/** The fields of `d`: what waits for it, else what the file has. */
const fieldsOf = (d: NoteDialogState<N>): Required<NoteTyped> => ({
  text: d.typed?.text ?? (d.kind === "comment" ? d.text : ""),
  reply: d.typed?.reply ?? "",
  address: d.typed?.address ?? (d.kind === "link" ? d.address : ""),
});
const typed = ref(fieldsOf(props.dialog));
const done = computed(() => props.dialog.kind === "comment" && !!props.dialog.note?.done);
const expanded = ref(false);
const fullThread = () => (props.dialog.kind === "comment" && props.dialog.note ? [props.dialog.note, ...props.dialog.note.replies] : []);
/** A resolved note's thread is collapsed to its first comment until expanded. */
const thread = () => (done.value && !expanded.value ? fullThread().slice(0, 1) : fullThread());
const title = computed(() => t(props.dialog.kind === "comment" ? "note_title" : "link_title", { cell: props.cell }));
const field = ref<HTMLTextAreaElement | HTMLInputElement | null>(null);

const focus = () => void nextTick(() => field.value?.focus());
onMounted(focus);

watch(typed, (now) => emit("typing", { ...now }), { deep: true, flush: "sync" });
/** The cell of the dialog shown. */
let cell = props.cell;
watch(
  () => props.dialog,
  (now, was) => {
    typed.value = fieldsOf(now);
    // After a write of one of its fields it is still the same box.
    if (now.kind === was.kind && cell === props.cell) return;
    cell = props.cell;
    expanded.value = false;
    focus();
  },
);

/** A resolved note takes no reply until it is reopened. */
const sendable = computed(() => !done.value && !!typed.value.reply.trim());

function onKey(e: KeyboardEvent) {
  e.stopPropagation();
  if (e.key === "Escape") {
    e.preventDefault();
    emit("cancel");
  } else if (e.key === "Enter" && props.dialog.kind === "link" && !e.isComposing) {
    e.preventDefault();
    emit("save-link", typed.value.address);
  } else if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && props.dialog.kind === "comment") {
    e.preventDefault();
    if ((e.target as HTMLElement | null)?.dataset?.testid === "canvas-note-reply") {
      if (sendable.value) emit("reply", typed.value.reply);
    } else emit("save-comment", typed.value.text);
  }
}

const CHIP = "ao:py-0 ao:px-[4px] ao:border ao:rounded-[4px]";
const FIELD = "canvas-note-field ao:w-full ao:py-[4px] ao:px-[6px] ao:text-[13px] ao:text-inherit ao:bg-transparent ao:border ao:border-border ao:rounded-[4px] ao:resize-y";
const BTN = "canvas-note-btn ao:py-[2px] ao:px-[10px] ao:text-[12px] ao:border ao:rounded-[4px] ao:disabled:opacity-50 ao:disabled:cursor-not-allowed";
const PLAIN = [BTN, "ao:border-border"];
</script>

<template>
  <div
    class="canvas-note-dialog ao:absolute ao:top-[40px] ao:left-1/2 ao:[transform:translateX(-50%)] ao:z-20 ao:flex ao:flex-col ao:gap-[6px] ao:w-[280px] ao:py-[10px] ao:px-[12px] ao:text-[13px] ao:bg-card ao:text-foreground ao:border ao:border-border ao:rounded-[6px] ao:[box-shadow:0_6px_20px_rgb(0_0_0/18%)]"
    role="dialog"
    :aria-label="title"
    data-testid="canvas-note-dialog"
    :data-kind="dialog.kind"
    @keydown="onKey"
    @mousedown.stop
    @pointerdown.stop
  >
    <div class="ao:flex ao:items-center ao:gap-1 ao:font-medium">
      {{ title }}
      <HelpTip :text="t(dialog.kind === 'comment' ? 'note_tip' : 'link_tip')" testid="canvas-note-help" side="bottom" />
    </div>
    <div v-if="done" class="ao:flex ao:items-center ao:gap-2 ao:text-xs">
      <span :class="['canvas-note-done ao:text-muted-foreground ao:border-border', CHIP]" data-testid="canvas-note-done">{{ t("note_done") }}</span>
      <button v-if="fullThread().length > 1" type="button" class="canvas-note-more ao:text-primary" data-testid="canvas-note-expand" @click="expanded = !expanded">
        {{ t(expanded ? "note_collapse" : "note_expand", { n: fullThread().length - 1 }) }}
      </button>
    </div>
    <div
      v-if="fullThread().length > 1 || done || (dialog.kind === 'comment' && dialog.note?.byAgent)"
      :class="['canvas-note-thread ao:flex ao:flex-col ao:gap-[4px] ao:max-h-[160px] ao:overflow-y-auto ao:text-[12px]', done && 'muted ao:text-muted-foreground']"
      data-testid="canvas-note-thread"
    >
      <div v-for="(e, i) in thread()" :key="i" :class="['canvas-note-entry', i > 0 && 'ao:pt-[4px] ao:border-t ao:border-t-border']" data-testid="canvas-note-thread-entry" :data-agent="e.byAgent ? 'true' : undefined">
        <span class="ao:font-medium">{{ e.author }}</span>
        <span v-if="e.byAgent" :class="['canvas-note-agent ao:ms-[4px] ao:text-agent ao:border-agent', CHIP]">{{ agentBadge ?? t("note_agent_badge") }}</span>
        <div class="ao:whitespace-pre-wrap">{{ e.text }}</div>
      </div>
    </div>
    <textarea v-if="dialog.kind === 'comment'" ref="field" v-model="typed.text" rows="4" :class="FIELD" data-testid="canvas-note-text" :placeholder="t('note_placeholder')"></textarea>
    <input v-else ref="field" v-model="typed.address" type="text" :class="FIELD" data-testid="canvas-link-address" spellcheck="false" autocomplete="off" :placeholder="t('link_placeholder')" />
    <div v-if="dialog.kind === 'comment' && dialog.exists && (!done || typed.reply)" class="ao:flex ao:items-start ao:gap-2">
      <textarea v-model="typed.reply" rows="2" :class="FIELD" data-testid="canvas-note-reply" :placeholder="t('note_reply_placeholder')"></textarea>
      <button type="button" :class="PLAIN" data-testid="canvas-note-reply-send" :disabled="!sendable" @click="emit('reply', typed.reply)">{{ t("note_reply_send") }}</button>
    </div>
    <div class="ao:flex ao:items-center ao:justify-end ao:gap-2 ao:pt-1">
      <button v-if="dialog.kind === 'comment' && dialog.exists" type="button" :class="[PLAIN, 'ao:me-auto']" data-testid="canvas-note-delete" @click="emit('delete-comment')">{{ t("note_delete") }}</button>
      <span v-if="dialog.kind === 'comment' && dialog.exists" class="ao:flex ao:items-center ao:gap-1">
        <button type="button" :class="PLAIN" data-testid="canvas-note-resolve" :data-done="done ? 'true' : undefined" @click="emit('resolve', !done)">
          {{ t(done ? "note_reopen" : "note_resolve") }}
        </button>
        <HelpTip :text="t('note_resolve_tip')" testid="canvas-note-resolve-help" side="top" />
      </span>
      <button v-if="dialog.kind === 'link' && dialog.exists" type="button" :class="[PLAIN, 'ao:me-auto']" data-testid="canvas-link-remove" @click="emit('remove-link')">{{ t("link_remove") }}</button>
      <button type="button" :class="PLAIN" @click="emit('cancel')">{{ t("dialog_cancel") }}</button>
      <button type="button" :class="[BTN, 'primary ao:bg-primary ao:text-white ao:border-primary']" data-testid="canvas-note-save" @click="dialog.kind === 'comment' ? emit('save-comment', typed.text) : emit('save-link', typed.address)">{{ t("note_save") }}</button>
    </div>
  </div>
</template>
