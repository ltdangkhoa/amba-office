/** Files with a password. The typed one goes to the Rust side once and is kept nowhere here. */
import { ref } from "vue";
import { commands } from "./commands";
import type { Office } from "./office";
import { isOfficeError } from "./words";

/** Whether the file stays closed until its password is given. */
export const needsPassword = (e: unknown): boolean => isOfficeError(e) && e.code === "password";

/** Numbers the tries, so that a late cancelling never stops another one. */
let attempts = 0;

/** Tries the password until the signal is aborted. The prompt reads the reason from the text of the error. */
export async function tryPassword({ file, markPassword }: Pick<Office, "file" | "markPassword">, password: string, signal: AbortSignal): Promise<void> {
  const attempt = ++attempts;
  signal.addEventListener("abort", () => void commands.cancelUnlock(file.id, attempt).catch(() => {}), { once: true });
  try {
    await commands.unlock(file.id, password, attempt);
  } catch (e) {
    throw new Error(isOfficeError(e) ? e.code : "failed");
  }
  markPassword();
}

/** For the port of a document editor, which hands on no more than the text of an error. */
export function useLocked({ documentErrorText }: Pick<Office, "documentErrorText">) {
  const locked = ref(false);
  return {
    locked,
    errorText(e: unknown): string {
      locked.value = needsPassword(e);
      return documentErrorText(e);
    },
  };
}
