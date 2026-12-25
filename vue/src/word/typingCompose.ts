/** Text composed at the caret (Telex, VNI, kana, dead keys) for `useWordTyping`: underlined while it is
 * composed and written once, when it ends. */
import type { ShallowRef } from "vue";
import type { Aim } from "./caretAim";
import type { typingClose } from "./typingClose";
import type { Session, TypingCore } from "./typingSession";

export interface ComposeOptions extends Pick<TypingCore, "ed" | "session"> {
  end: Pick<ReturnType<typeof typingClose>, "composing" | "composed">;
  composition: ShallowRef<string>;
  dead: (s: Session) => boolean;
  writable: () => boolean;
  enqueue: (job: () => Promise<unknown> | unknown) => Promise<unknown>;
  target: () => Promise<{ s: Session; cut: boolean } | null>;
  insert: (text: string, own: boolean, from?: Aim) => void;
}

export function typingCompose({ ed, session, end, composition, dead, writable, enqueue, target, insert }: ComposeOptions) {
  /** Where the text being composed was begun: a click that ends it does not take it along. */
  let composer: Aim | undefined;
  function compositionStart() {
    end.composing();
    composer = ed.aims.now();
    if (!writable()) return;
    void enqueue(async () => {
      const t = await target();
      if (t?.cut) t.s.composing = true;
    });
  }
  function compositionUpdate(data: string) {
    if (!end.composed()) composition.value = data;
  }
  function compositionEnd(data: string) {
    composition.value = "";
    if (!end.composed()) insert(data, false, composer);
    composer = undefined;
    // Given up: a selection whose removal was refused stays without it.
    if (!data) void enqueue(() => session.value?.composing && ((session.value.composing = false), dead(session.value) && (session.value = null)));
    end.composing();
  }
  return { compositionStart, compositionUpdate, compositionEnd };
}
