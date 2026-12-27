/** Files with a password. The typed one goes to the Rust side once and is kept nowhere here. */
import { ref } from "vue";
import { documentErrorText, isStudioError } from "../i18n";
import { commands } from "./commands";
import { markPassword, type OpenFile } from "./files";

/** Whether the file stays closed until its password is given. */
export const needsPassword = (e: unknown): boolean => isStudioError(e) && e.code === "password";

/** Numbers the tries, so that a late cancelling never stops another one. */
let attempts = 0;

/** Tries the password until the signal is aborted. The prompt reads the reason from the text of the error. */
export async function tryPassword(file: OpenFile, password: string, signal: AbortSignal): Promise<void> {
  const attempt = ++attempts;
  signal.addEventListener("abort", () => void commands.cancelUnlock(file.id, attempt).catch(() => {}), { once: true });
  try {
    await commands.unlock(file.id, password, attempt);
  } catch (e) {
    throw new Error(isStudioError(e) ? e.code : "failed");
  }
  markPassword(file);
}

/** For the port of a document editor, which hands on no more than the text of an error. */
export function useLocked() {
  const locked = ref(false);
  return {
    locked,
    errorText(e: unknown): string {
      locked.value = needsPassword(e);
      return documentErrorText(e);
    },
  };
}
