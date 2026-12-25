<script setup lang="ts">
/**
 * A question over the whole window that is answered with a text, and a check box under it when
 * `question.check` is set. The box starts focused with its text selected, Enter is OK, Esc is
 * Cancel. Show it with `askPrompt`, which needs no place in a template.
 */
import { ref } from "vue";
import { AlertDialogContent, AlertDialogDescription, AlertDialogOverlay, AlertDialogPortal, AlertDialogRoot, AlertDialogTitle } from "reka-ui";
import type { PromptAnswer, PromptQuestion } from "./confirm";

const props = defineProps<{ question: PromptQuestion }>();
/** Null: Cancel. */
const emit = defineEmits<{ (e: "answer", answer: PromptAnswer | null): void }>();
const input = ref<HTMLInputElement | null>(null);
const value = ref(props.question.defaultValue ?? "");
const checked = ref(props.question.check?.checked ?? false);

function onFocus(e: Event) {
  e.preventDefault();
  input.value?.focus();
  input.value?.select();
}
/** The box is read, not the model: `v-model` waits for the end of an input method's word. */
const accept = () => emit("answer", { value: input.value?.value ?? value.value, checked: checked.value });
function onEnter(e: KeyboardEvent) {
  // The Enter that ends an input method's word is not the dialog's.
  if (e.isComposing || e.keyCode === 229) return;
  e.preventDefault();
  accept();
}
</script>

<template>
  <AlertDialogRoot :open="true" @update:open="(open: boolean) => void (open || emit('answer', null))">
    <AlertDialogPortal>
      <AlertDialogOverlay class="prompt-shade" />
      <AlertDialogContent class="prompt-box" data-testid="confirm-dialog" data-kind="prompt" @open-auto-focus="onFocus">
        <div class="prompt-text">
          <AlertDialogTitle class="prompt-title">{{ question.title }}</AlertDialogTitle>
          <AlertDialogDescription v-if="question.message" class="prompt-message">{{ question.message }}</AlertDialogDescription>
          <label class="prompt-field">
            <span v-if="question.inputLabel">{{ question.inputLabel }}</span>
            <input ref="input" v-model="value" type="text" class="prompt-input" spellcheck="false" autocomplete="off" :placeholder="question.placeholder" :aria-label="question.inputLabel || question.title" data-testid="confirm-dialog-input" @keydown.enter="onEnter" />
          </label>
          <label v-if="question.check" class="prompt-check">
            <input v-model="checked" type="checkbox" data-testid="confirm-dialog-check" />
            <span>{{ question.check.label }}</span>
          </label>
        </div>
        <footer class="prompt-buttons">
          <button type="button" class="prompt-button" data-testid="confirm-dialog-cancel" @click="emit('answer', null)">{{ question.cancelLabel }}</button>
          <button type="button" class="prompt-button primary" data-testid="confirm-dialog-confirm" @click="accept">{{ question.confirmLabel }}</button>
        </footer>
      </AlertDialogContent>
    </AlertDialogPortal>
  </AlertDialogRoot>
</template>

<style scoped>
.prompt-shade {
  position: fixed;
  inset: 0;
  z-index: 60;
  background: rgb(0 0 0 / 0.4);
}

.prompt-box {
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

.prompt-text {
  flex: 1;
  min-height: 0;
  padding: 1.5rem 1.5rem 1rem;
  overflow-y: auto;
  overflow-wrap: anywhere;
}

.prompt-title {
  margin: 0 0 0.375rem;
  font-size: 1rem;
  font-weight: 600;
  line-height: 1.375;
}

.prompt-message {
  margin: 0;
  font-size: 0.875rem;
  line-height: 1.625;
  color: var(--ao-color-muted-foreground);
  white-space: pre-line;
}

.prompt-field {
  display: flex;
  flex-direction: column;
  gap: 0.375rem;
  margin-top: 0.75rem;
  font-size: 0.8125rem;
  font-weight: 500;
}

.prompt-input {
  box-sizing: border-box;
  width: 100%;
  height: 2.375rem;
  padding: 0 0.75rem;
  font: inherit;
  font-size: 0.875rem;
  font-weight: 400;
  color: inherit;
  background: var(--ao-color-background);
  border: 1px solid var(--ao-color-input);
  border-radius: 0.5rem;
}

.prompt-check {
  display: flex;
  gap: 0.5rem;
  align-items: center;
  margin-top: 0.75rem;
  font-size: 0.875rem;
  cursor: pointer;
}

.prompt-buttons {
  display: flex;
  flex-shrink: 0;
  gap: 0.625rem;
  justify-content: flex-end;
  padding: 1rem 1.5rem;
  border-top: 1px solid var(--ao-color-border);
}

.prompt-button {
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

.prompt-button:hover {
  background: var(--ao-color-muted);
}

.prompt-button.primary {
  color: var(--ao-color-primary-foreground);
  background: var(--ao-color-primary);
  border-color: var(--ao-color-primary);
}

.prompt-input:focus-visible,
.prompt-button:focus-visible {
  outline: 2px solid var(--ao-color-ring);
  outline-offset: 2px;
}
</style>
