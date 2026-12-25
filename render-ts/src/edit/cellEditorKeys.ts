/** Which keys are the cell editor's, the grid's or an input method's (`cellEditor.ts`). */

/** The parts of a key event the session reads (a DOM `KeyboardEvent` fits). */
export interface CellEditorKey {
  key: string;
  shiftKey?: boolean;
  ctrlKey?: boolean;
  metaKey?: boolean;
  altKey?: boolean;
  isComposing?: boolean;
  keyCode?: number;
  /** The key is held down. */
  repeat?: boolean;
  /** The editor's text field for keys inside the editor. */
  target?: unknown;
  preventDefault(): void;
  stopPropagation?(): void;
}

/** Keys that leave a check alone. */
const STAYS = new Set(["Escape", "Shift", "Meta", "Control", "Alt", "AltGraph", "CapsLock", "NumLock", "ScrollLock", "Fn"]);

/**
 * Whether a key pressed while a committed text is still being checked belongs to the next cell
 * (`leaveCheck`): it types, edits, moves or is a command, a second Enter or Tab too. Esc and
 * modifiers alone do not, nor does the committing Enter or Tab while it is held down.
 */
export function goesOn(e: Pick<CellEditorKey, "key" | "ctrlKey" | "metaKey" | "altKey" | "isComposing" | "keyCode" | "repeat">): boolean {
  if (standbyKey(e as CellEditorKey) !== "key") return true;
  return !STAYS.has(e.key) && !(e.repeat && (e.key === "Enter" || e.key === "Tab"));
}

/**
 * What a key does that a text field got while it stands by for the grid (empty, no cell edited):
 * `"composing"` belongs to the input method alone; `"text"` is typed by the field itself, never
 * by the page, so that an input method sees the first letter too: the text that then arrives in
 * the field opens the editor; `"key"` is the grid's, as if the grid had the focus.
 */
export function standbyKey(e: CellEditorKey): "composing" | "text" | "key" {
  const one = e.key.length === 1;
  if (e.isComposing || (e.keyCode === 229 && !one)) return "composing";
  return e.keyCode === 229 || (one && !e.ctrlKey && !e.metaKey && !e.altKey) ? "text" : "key";
}

/**
 * Input that opens no editor when it reaches the empty field: undo and redo of the field's own
 * past, deletions, line breaks, and what a paste or a drop would insert (the grid pastes cells).
 */
export function standbyIgnores(inputType: string | undefined): boolean {
  return /^(history|format)|^delete(?!Composition)|^insert(LineBreak|Paragraph|From(Paste|Drop|Yank))/.test(inputType ?? "");
}
