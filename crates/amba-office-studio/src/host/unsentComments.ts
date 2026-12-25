/** The comments and replies typed in one document and not sent. They live as long as its pane. */
import type { WordCommentBox, WordUnsent } from "amba-office-vue/word";
import { reactive } from "vue";
import { signature } from "./author";

/** `stray`: takes a text whose paragraph or comment is gone. */
export function useUnsentComments(stray: (text: string) => void) {
  const texts = reactive(new Map<string, { kind: WordCommentBox["kind"]; key: string; text: string }>());
  const idOf = (b: WordCommentBox) => JSON.stringify([b.kind, b.key]);
  const read = (b: WordCommentBox) => texts.get(idOf(b))?.text ?? "";
  const keep = ({ kind, key }: WordCommentBox, text: string) => void (text ? texts.set(idOf({ kind, key }), { kind, key, text }) : texts.delete(idOf({ kind, key })));
  const unsent: WordUnsent = {
    read,
    keep,
    move(from, to) {
      // The other text stays, before this one.
      if (read(from)) keep(to, [read(to), read(from)].filter(Boolean).join("\n"));
      keep(from, "");
    },
    only(kind, stands) {
      const gone = [...texts.values()].filter((b) => b.kind === kind && !stands(b.key));
      for (const b of gone) keep(b, "");
      const text = gone.map((b) => b.text.trim()).filter(Boolean).join("\n");
      if (text) stray(text);
    },
    author: signature,
  };
  /** The first text that waits to be sent. */
  const waits = () => [...texts.values()].map((b) => b.text.trim()).find(Boolean) ?? null;
  return { unsent, waits };
}
