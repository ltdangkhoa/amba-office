/**
 * Why the Word page view refused an edit, for developers and the QA sweep (`w3-type-sweep`):
 * dev builds only. Every warning notice the editor shows is recorded with its message key, and
 * every refusal with its reason and the engine's sub-reason (`detail`, e.g. `run-line-break`)
 * or the caret-mapping failure, in a list the probe reads (newest last) and on the
 * console. The user still sees only the message; nothing here changes what is shown.
 */

export interface WordRefusalEntry {
  /** Milliseconds since page load. */
  at: number;
  /** A notice shown: its message key. */
  key?: string;
  /** A refusal: the engine's `reason` (`unsupported`, `field` …) or the view's own (`caret`). */
  reason?: string;
  /** The rule behind it (engine sub-reason or view check). */
  detail?: string;
}

const MAX = 400;

const entries: WordRefusalEntry[] = [];

/** What was recorded, oldest first. */
export const wordRefusals = (): WordRefusalEntry[] => [...entries];

/** Records a refusal (`reason`, `detail`) or a shown warning (`key`). */
export function logWordRefusal(e: Omit<WordRefusalEntry, "at">): void {
  if (!import.meta.env?.DEV || typeof window === "undefined") return;
  entries.push({ at: Math.round(performance.now()), ...e });
  if (entries.length > MAX) entries.splice(0, entries.length - MAX);
  if (e.reason) console.warn(`[word] edit refused: ${e.reason}${e.detail ? ` (${e.detail})` : ""}`);
}
