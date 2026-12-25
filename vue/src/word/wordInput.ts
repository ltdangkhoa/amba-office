/**
 * The hidden textarea at the caret of the Word page view: its input, paste, IME
 * and focus events turned into typing (`useWordTyping`). Moved out of the viewer.
 */
import type { Ref } from "vue";
import type { useWordTyping } from "./useWordTyping";

export function wordInputHandlers(
  typing: ReturnType<typeof useWordTyping>,
  input: Ref<HTMLTextAreaElement | null>,
  inViewer: (n: Node | null) => boolean,
  /** Takes a pasted image; true when the paste held one. */
  pasteImage?: (e: ClipboardEvent) => boolean,
) {
  return {
    focusOut(e: FocusEvent) {
      if (!inViewer(e.relatedTarget as Node | null)) typing.release();
    },
    beforeInput(e: InputEvent) {
      if (e.isComposing || e.inputType === "insertCompositionText") return;
      e.preventDefault();
      if (e.inputType === "insertText" || e.inputType === "insertReplacementText") typing.insert(e.data ?? e.dataTransfer?.getData("text/plain") ?? "");
    },
    paste(e: ClipboardEvent) {
      if (pasteImage?.(e)) return;
      e.preventDefault();
      typing.paste(e.clipboardData?.getData("text/plain") ?? "", e.clipboardData?.getData("text/html") ?? "");
    },
    compositionEnd(e: CompositionEvent) {
      typing.compositionEnd(e.data ?? "");
      if (input.value) input.value.value = "";
    },
  };
}
