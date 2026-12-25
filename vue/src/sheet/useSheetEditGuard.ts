/**
 * The guard of a file the grid only shows. A format that is read-only (`legacy`): every blocked
 * edit (a typed key, F2, Enter, Delete, cut, paste, a double click) shows the same prompt instead
 * of failing silently. A file the host locks (`locked`): the edit stops before the editor opens,
 * and the lock's hint shows once, not on every key.
 */
export function useSheetEditGuard(o: { legacy: () => boolean; prompt: () => void; locked?: () => boolean; lockedPrompt?: () => void }) {
  const active = () => o.legacy() || !!o.locked?.();
  let hinted = false;

  /** True (after the prompt) when the file is legacy or locked: the caller stops its edit. */
  function block(): boolean {
    if (o.legacy()) {
      o.prompt();
      return true;
    }
    if (!o.locked?.()) return false;
    if (!hinted) o.lockedPrompt?.();
    hinted = true;
    return true;
  }

  /** Keys that would edit: printable characters, F2, Enter, Delete, Backspace, cut and paste. */
  function handleKey(e: KeyboardEvent): boolean {
    if (!active() || e.isComposing || e.altKey) return false;
    const k = e.key.toLowerCase();
    const edits = e.ctrlKey || e.metaKey
      ? k === "x" || k === "v"
      : e.key === "F2" || e.key === "Delete" || e.key === "Backspace" || (e.key === "Enter" && !e.shiftKey) || (e.key.length === 1 && !(e.key === " " && e.shiftKey));
    if (!edits) return false;
    e.preventDefault();
    return block();
  }

  function onPaste(e: ClipboardEvent) {
    if (!active()) return false;
    e.preventDefault();
    return block();
  }

  return { block, handleKey, onPaste };
}
