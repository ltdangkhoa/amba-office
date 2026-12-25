/**
 * A busy flag that turns on only when the work outlasts `delayMs`: a fast sheet
 * open never flashes a spinner. `begin` returns a token; `end(token)` from a stale piece of work
 * (a newer `begin` came since) changes nothing, so an old load never clears a newer one's
 * indicator. `end()` with no token clears whatever is running (close, sheet change).
 */
import { readonly, ref } from "vue";

export const SHOW_AFTER_MS = 300;

export function delayedFlag(delayMs = SHOW_AFTER_MS) {
  const shown = ref(false);
  let token = 0;
  let running = false;
  let timer: ReturnType<typeof setTimeout> | null = null;

  function stopTimer() {
    if (timer) clearTimeout(timer);
    timer = null;
  }

  /** Starts (or restarts) the work; an indicator already shown stays shown. */
  function begin(): number {
    stopTimer();
    const mine = ++token;
    running = true;
    if (!shown.value) {
      timer = setTimeout(() => {
        timer = null;
        if (mine === token && running) shown.value = true;
      }, delayMs);
    }
    return mine;
  }

  function end(of?: number) {
    if (of !== undefined && of !== token) return;
    token++;
    running = false;
    stopTimer();
    shown.value = false;
  }

  return { shown: readonly(shown), begin, end, running: () => running };
}
