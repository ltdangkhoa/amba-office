<script lang="ts">
import type { OfficeMessageKey } from "../i18n";

/** The texts of the prompt. */
export type PasswordTextKey = Extract<OfficeMessageKey, `office_password_${string}`>;
</script>

<script setup lang="ts">
/**
 * Asks for the password of a protected file. The password goes once to the host's `unlock` and nowhere
 * else: not into an event, a log or an error text, and the field is emptied on every submit and when the
 * prompt closes. What the host says of a refusal is not shown; only which of the known reasons it names
 * (`crypto_wrong_password`, `crypto_unsupported`) chooses the text.
 *
 * `unlocked` asks the host to read the file again. Give the prompt a `key` per file: what is half typed
 * for one file is then gone when another one is shown.
 */
import { onBeforeUnmount, ref } from "vue";
import { HelpTip } from "../help-tip";
import { useOfficeI18n } from "../i18n";
import { Icon } from "../icon";

const props = defineProps<{
  /** Opens the file with the password. Rejects when it stays closed. */
  unlock: (password: string) => Promise<unknown>;
  /** The host's texts; default: the package's own, in the locale of `provideOfficeI18n`. */
  text?: (key: PasswordTextKey) => string;
}>();
const emit = defineEmits<{ unlocked: [] }>();
const { t } = useOfficeI18n();
const say = (key: PasswordTextKey) => (props.text ?? t)(key);

const field = ref<HTMLInputElement | null>(null);
const password = ref("");
const busy = ref(false);
const cancelled = ref(false);
const error = ref<PasswordTextKey | null>(null);

function reason(message: string): PasswordTextKey {
  if (/\bcrypto_wrong_password\b/.test(message)) return "office_password_wrong";
  if (/\bcrypto_unsupported\b/.test(message)) return "office_password_unsupported";
  return "office_password_failed";
}

/** Empties the field itself too: an element on its way out is not rendered again. */
function clear() {
  password.value = "";
  if (field.value) field.value.value = "";
}
onBeforeUnmount(clear);

async function submit() {
  if (busy.value || !password.value) return;
  const typed = password.value;
  clear();
  busy.value = true;
  error.value = null;
  try {
    await props.unlock(typed);
    emit("unlocked");
  } catch (e) {
    error.value = reason(e instanceof Error ? e.message : String(e));
  } finally {
    busy.value = false;
  }
}

function cancel() {
  clear();
  error.value = null;
  cancelled.value = true;
}
</script>

<template>
  <div v-if="cancelled" class="office-password-note" data-testid="office-password-locked">
    <Icon icon="mdi:lock-outline" width="16" class="office-password-icon" />
    <span>{{ say("office_password_locked") }}</span>
    <button type="button" class="office-password-retry" data-testid="office-password-retry" @click="cancelled = false">{{ say("office_password_retry") }}</button>
  </div>
  <form v-else class="office-password" data-testid="office-password-prompt" @submit.prevent="submit">
    <div class="office-password-title">
      <Icon icon="mdi:lock-outline" width="16" class="office-password-icon" />
      <span>{{ say("office_password_title") }}</span>
      <HelpTip :text="say('office_password_help')" testid="office-password-help" />
    </div>
    <input
      ref="field"
      v-model="password"
      type="password"
      autocomplete="off"
      class="office-password-input"
      data-testid="office-password-input"
      :placeholder="say('office_password_label')"
      :aria-label="say('office_password_label')"
      :disabled="busy"
    />
    <p v-if="error" class="office-password-error" role="alert" data-testid="office-password-error">{{ say(error) }}</p>
    <div class="office-password-buttons">
      <button type="submit" class="office-password-btn primary" data-testid="office-password-submit" :disabled="busy || !password">
        <Icon v-if="busy" icon="mdi:loading" width="14" class="office-password-busy" />{{ say("office_password_open") }}
      </button>
      <button type="button" class="office-password-btn" data-testid="office-password-cancel" @click="cancel">{{ say("office_password_cancel") }}</button>
    </div>
  </form>
</template>

<style scoped>
.office-password-note {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  box-sizing: border-box;
  padding: 0.5rem 0.75rem;
  font-size: 0.8125rem;
  line-height: 1.625;
  background: color-mix(in srgb, var(--ao-color-muted) 40%, transparent);
  border: 1px solid var(--ao-color-border);
  border-radius: 0.625rem;
}

.office-password-icon {
  flex-shrink: 0;
}

.office-password-retry {
  margin: 0;
  padding: 0;
  font: inherit;
  color: inherit;
  text-decoration: underline;
  background: transparent;
  border: 0;
}

.office-password-retry:hover {
  color: var(--ao-color-primary);
}

.office-password {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
  box-sizing: border-box;
  max-width: 360px;
  margin: 0;
  padding: 0.75rem;
  background: var(--ao-color-card);
  border: 1px solid var(--ao-color-border);
  border-radius: 0.625rem;
}

.office-password-title {
  display: flex;
  align-items: center;
  gap: 0.25rem;
  font-size: 0.90625rem;
  line-height: 1.35rem;
  font-weight: 500;
}

.office-password-input {
  box-sizing: border-box;
  width: 100%;
  height: 2rem;
  margin: 0;
  padding: 0.5rem 1.25rem;
  font-family: inherit;
  font-size: 0.90625rem;
  line-height: 1.35rem;
  color: inherit;
  background: transparent;
  border: 1px solid var(--ao-color-input);
  border-radius: 0.625rem;
  box-shadow: 0 1px 2px 0 rgb(0 0 0 / 0.05);
}

.office-password-input::placeholder {
  color: var(--ao-color-muted-foreground);
}

.office-password-input:focus-visible {
  outline: none;
  border-color: var(--ao-color-primary);
  box-shadow: 0 0 0 1px var(--ao-color-primary), 0 1px 2px 0 rgb(0 0 0 / 0.05);
}

.office-password-input:disabled {
  cursor: not-allowed;
  opacity: 0.5;
}

.office-password-error {
  margin: 0;
  font-size: 0.8125rem;
  line-height: 1.15rem;
  color: var(--ao-color-destructive);
}

.office-password-buttons {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}

.office-password-btn {
  box-sizing: border-box;
  height: 2rem;
  margin: 0;
  padding: 0 0.75rem;
  font-family: inherit;
  font-size: 0.90625rem;
  line-height: 1.35rem;
  color: inherit;
  background: transparent;
  border: 1px solid var(--ao-color-border);
  border-radius: 0.625rem;
}

.office-password-btn:hover {
  background: var(--ao-color-muted);
}

.office-password-btn.primary {
  color: var(--ao-color-primary-foreground);
  background: var(--ao-color-primary);
  border: 0;
}

.office-password-btn:disabled {
  opacity: 0.5;
}

.office-password-busy {
  margin-inline-end: 0.25rem;
  animation: ao-password-spin 0.9s linear infinite;
}

@keyframes ao-password-spin {
  to {
    transform: rotate(360deg);
  }
}
</style>
