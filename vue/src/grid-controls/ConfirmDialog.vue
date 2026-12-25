<script setup lang="ts">
/**
 * A question over the whole window with up to three answers: OK alone (`kind` alert), two
 * buttons, or three with `noLabel` (Yes / No / Cancel). It holds the focus, starts on the first
 * answer (on Cancel when the question is `destructive`, or on the one it names with `start`) and
 * gives the focus back when it goes. Esc is Cancel, or OK where that is all there is. Enter held
 * down answers nothing: it was pressed for what came before. Show it with `askConfirm`, which
 * needs no place in a template.
 */
import { ref } from "vue";
import { AlertDialogContent, AlertDialogDescription, AlertDialogOverlay, AlertDialogPortal, AlertDialogRoot, AlertDialogTitle } from "reka-ui";
import type { ConfirmAnswer, ConfirmQuestion } from "./confirm";

const props = defineProps<{ question: ConfirmQuestion }>();
const emit = defineEmits<{ (e: "answer", answer: ConfirmAnswer): void }>();
const first = ref<HTMLButtonElement | null>(null);
const no = ref<HTMLButtonElement | null>(null);
const cancel = ref<HTMLButtonElement | null>(null);

function onFocus(e: Event) {
  e.preventDefault();
  const { start, destructive } = props.question;
  const named = start && { confirm: first, no, cancel }[start].value;
  (named || (destructive && cancel.value) || first.value)?.focus();
}
/** The browser clicks the focused button for a repeated Enter too, unless the key is taken. */
function onEnter(e: KeyboardEvent) {
  if (e.repeat) e.preventDefault();
}
const onOpen = (open: boolean) => void (open || emit("answer", props.question.kind === "alert" ? "confirm" : "cancel"));
</script>

<template>
  <AlertDialogRoot :open="true" @update:open="onOpen">
    <AlertDialogPortal>
      <AlertDialogOverlay class="confirm-shade" />
      <AlertDialogContent class="confirm-box" data-testid="confirm-dialog" :data-kind="question.kind" @open-auto-focus="onFocus" @keydown.enter="onEnter">
        <div class="confirm-text">
          <AlertDialogTitle class="confirm-title">{{ question.title }}</AlertDialogTitle>
          <AlertDialogDescription class="confirm-message">{{ question.message }}</AlertDialogDescription>
        </div>
        <footer class="confirm-buttons">
          <button v-if="question.kind === 'confirm'" ref="cancel" type="button" class="confirm-button" data-testid="confirm-dialog-cancel" @click="emit('answer', 'cancel')">{{ question.cancelLabel }}</button>
          <button v-if="question.kind === 'confirm' && question.noLabel" ref="no" type="button" class="confirm-button" data-testid="confirm-dialog-no" @click="emit('answer', 'no')">{{ question.noLabel }}</button>
          <button ref="first" type="button" class="confirm-button primary" data-testid="confirm-dialog-confirm" @click="emit('answer', 'confirm')">{{ question.confirmLabel }}</button>
        </footer>
      </AlertDialogContent>
    </AlertDialogPortal>
  </AlertDialogRoot>
</template>

<style scoped>
.confirm-shade {
  position: fixed;
  inset: 0;
  z-index: 60;
  background: rgb(0 0 0 / 0.4);
}

.confirm-box {
  position: fixed;
  top: 50%;
  left: 50%;
  z-index: 60;
  display: flex;
  flex-direction: column;
  box-sizing: border-box;
  width: calc(100vw - 2rem);
  max-width: 28rem;
  max-height: 85vh;
  overflow: hidden;
  transform: translate(-50%, -50%);
  color: var(--ao-color-foreground);
  background: var(--ao-color-card);
  border: 1px solid var(--ao-color-border);
  border-radius: 1rem;
  box-shadow: 0 25px 50px -12px rgb(0 0 0 / 0.25);
}

.confirm-text {
  flex: 1;
  min-height: 0;
  padding: 1.5rem 1.5rem 1rem;
  overflow-y: auto;
  overflow-wrap: anywhere;
}

.confirm-title {
  margin: 0 0 0.375rem;
  font-size: 1rem;
  font-weight: 600;
  line-height: 1.375;
}

.confirm-message {
  margin: 0;
  font-size: 0.875rem;
  line-height: 1.625;
  color: var(--ao-color-muted-foreground);
  white-space: pre-line;
}

.confirm-buttons {
  display: flex;
  flex-shrink: 0;
  gap: 0.625rem;
  justify-content: flex-end;
  padding: 1rem 1.5rem;
  border-top: 1px solid var(--ao-color-border);
}

.confirm-button {
  min-width: 4.5rem;
  height: 2.25rem;
  padding: 0 1rem;
  font-size: 0.875rem;
  font-weight: 500;
  color: inherit;
  cursor: pointer;
  background: var(--ao-color-card);
  border: 1px solid var(--ao-color-border);
  border-radius: 0.5rem;
}

.confirm-button:hover {
  background: var(--ao-color-muted);
}

.confirm-button.primary {
  color: var(--ao-color-primary-foreground);
  background: var(--ao-color-primary);
  border-color: var(--ao-color-primary);
}

.confirm-button:focus-visible {
  outline: 2px solid var(--ao-color-ring);
  outline-offset: 2px;
}
</style>
