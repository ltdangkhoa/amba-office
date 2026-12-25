/** What the studio calls the commands that lay a document out and that answer for typed text (`src/host/commands.ts`). */
import type { LayoutCalls } from "amba-office-qa/wordFeel";

export const LAYOUT_CALLS: LayoutCalls = { layoutCommands: ["studio_word_layout", "studio_word_layout_update"], typedCommand: "studio_word_typed_lines" };
