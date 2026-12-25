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
 * (`crypto_wrong_password`, `crypto_unsupported`, `crypto_limit`, `crypto_corrupt`) chooses the text. A
 * file that no password opens is a note without a field.
 *
 * Cancel and Esc stop a try that is under way: its signal is aborted and its answer is not waited for.
 *
 * `unlocked` asks the host to read the file again. Give the prompt a `key` per file: what is half typed
 * for one file is then gone when another one is shown.
 */
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useId } from "vue";
import { HelpTip } from "../help-tip";
import { useOfficeI18n } from "../i18n";
import { Icon } from "../icon";

const props = defineProps<{
  /** Opens the file with the password. Rejects when it stays closed. The signal is aborted when the person
   *  cancels or the prompt goes. */
  unlock: (password: string, signal: AbortSignal) => Promise<unknown>;
  /** The host's texts; default: the package's own, in the locale of `provideOfficeI18n`. */
  text?: (key: PasswordTextKey) => string;
  /** The file's name, shown under the title. */
  name?: string;
  /** Puts the focus into the field when the prompt comes. */
  autofocus?: boolean;
}>();
const emit = defineEmits<{ unlocked: []; cancelled: [] }>();
const { t } = useOfficeI18n();
const say = (key: PasswordTextKey) => (props.text ?? t)(key);

/** After this many ms the prompt says that it is still working. */
const SLOW = 400;

const id = useId();
const field = ref<HTMLInputElement | null>(null);
const again = ref<HTMLButtonElement | null>(null);
const password = ref("");
const busy = ref(false);
const slow = ref(false);
const cancelled = ref(false);
const error = ref<PasswordTextKey | null>(null);
/** No password opens the file. */
const closed = computed(() => error.value === "office_password_unsupported" || error.value === "office_password_damaged");
let trying: AbortController | null = null;
let timer: ReturnType<typeof setTimeout> | undefined;

function reason(message: string): PasswordTextKey {
  if (/\bcrypto_wrong_password\b/.test(message)) return "office_password_wrong";
  if (/\bcrypto_(unsupported|limit)\b/.test(message)) return "office_password_unsupported";
  if (/\bcrypto_corrupt\b/.test(message)) return "office_password_damaged";
  return "office_password_failed";
}

/** Empties the field itself too: an element on its way out is not rendered again. */
function clear() {
  password.value = "";
  if (field.value) field.value.value = "";
}

const focus = () => (field.value ?? again.value)?.focus();
defineExpose({ focus });

/** Ends the try that is under way, if any: nobody waits for its answer. */
function stop() {
  trying?.abort();
  trying = null;
  clearTimeout(timer);
  busy.value = slow.value = false;
}
onMounted(() => props.autofocus && focus());
onBeforeUnmount(() => {
  clear();
  stop();
});

async function submit() {
  if (busy.value || !password.value) return;
  const typed = password.value;
  clear();
  const mine = (trying = new AbortController());
  busy.value = true;
  error.value = null;
  timer = setTimeout(() => (slow.value = true), SLOW);
  let refused: PasswordTextKey | null = null;
  try {
    await props.unlock(typed, mine.signal);
  } catch (e) {
    refused = reason(e instanceof Error ? e.message : String(e));
  }
  if (trying !== mine) return;
  // Answered: there is nothing left to stop.
  trying = null;
  stop();
  if (!refused) return emit("unlocked");
  error.value = refused;
  await nextTick();
  if (!closed.value) focus();
}

async function cancel() {
  clear();
  stop();
  error.value = null;
  cancelled.value = true;
  emit("cancelled");
  await nextTick();
  focus();
}

async function retry() {
  cancelled.value = false;
  await nextTick();
  focus();
}
</script>

<template>
  <div v-if="cancelled" class="office-password-note" data-testid="office-password-locked">
    <Icon icon="mdi:lock-outline" width="16" class="office-password-icon" />
    <span>{{ say("office_password_locked") }}</span>
    <button ref="again" type="button" class="office-password-retry" data-testid="office-password-retry" @click="retry">{{ say("office_password_retry") }}</button>
  </div>
  <div v-else-if="error && closed" class="office-password-note" role="alert" data-testid="office-password-closed">
    <Icon icon="mdi:lock-outline" width="16" class="office-password-icon" />
    <span>
      <span v-if="name" class="office-password-name">{{ name }}</span>
      <span data-testid="office-password-error">{{ say(error) }}</span>
    </span>
  </div>
  <form
    v-else
    class="office-password"
    data-testid="office-password-prompt"
    role="group"
    :aria-labelledby="name ? `${id}-title ${id}-name` : `${id}-title`"
    :aria-busy="busy"
    @submit.prevent="submit"
    @keydown.esc.stop.prevent="cancel"
  >
    <div class="office-password-title">
      <Icon icon="mdi:lock-outline" width="16" class="office-password-icon" />
      <span :id="`${id}-title`">{{ say("office_password_title") }}</span>
      <HelpTip :text="say('office_password_help')" testid="office-password-help" />
    </div>
    <div v-if="name" :id="`${id}-name`" class="office-password-name" data-testid="office-password-name">{{ name }}</div>
    <input
      ref="field"
      v-model="password"
      type="password"
      autocomplete="off"
      autocapitalize="off"
      spellcheck="false"
      class="office-password-input"
      data-testid="office-password-input"
      :placeholder="say('office_password_label')"
      :aria-label="say('office_password_label')"
      :aria-describedby="error ? `${id}-error` : undefined"
      :aria-invalid="error ? true : undefined"
      :readonly="busy"
    />
    <p v-if="error" :id="`${id}-error`" class="office-password-error" role="alert" data-testid="office-password-error">{{ say(error) }}</p>
    <p class="office-password-status" role="status" data-testid="office-password-status">{{ slow ? say("office_password_checking") : "" }}</p>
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

.office-password-input:read-only {
  opacity: 0.5;
}

.office-password-error {
  margin: 0;
  font-size: 0.8125rem;
  line-height: 1.15rem;
  color: var(--ao-color-destructive);
}

.office-password-name {
  display: block;
  font-size: 0.8125rem;
  line-height: 1.15rem;
  overflow-wrap: anywhere;
}

.office-password-status {
  margin: 0;
  font-size: 0.8125rem;
  line-height: 1.15rem;
  color: var(--ao-color-muted-foreground);
}

/* Always there, so that a screen reader hears it change; without a text it takes no place. */
.office-password-status:empty {
  margin-top: -0.5rem;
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
