/** What the studio calls the commands that lay a document out and that answer for typed text (`commands.ts` of `amba-office-vue/tauri`). */
import type { LayoutCalls } from "amba-office-qa/wordFeel";

export const LAYOUT_CALLS: LayoutCalls = { layoutCommands: ["word_layout", "word_layout_update"], typedCommand: "word_typed_lines" };
