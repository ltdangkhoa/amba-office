/** Whether the paragraph a key was pressed in is a list item, for Backspace at its start and Enter in an empty one. */
import type { KeySpot } from "./typedKeys";
import type { TypingHeld } from "./typingHeld";
import type { Session, TypingCore } from "./typingSession";
import type { InList } from "./useWordList";

export function typingItem({ o, ed, pending: st }: Pick<TypingCore, "o" | "ed" | "pending">, held: Pick<TypingHeld, "lost">) {
  /** The paragraph just taken out of its list, for the keys pressed right behind that key (`at`). */
  let ended: { at: KeySpot; item: NonNullable<Session["item"]> } | null = null;
  const none = () => ({ is: false, l: o.layout.value });

  /** The paragraph of the pages that tells of `s`, and whether the file has it at that number too, wherever the
   * page's caret is; null where only the pages to come tell. */
  function tells(s: Session): { paragraph: number; sure: boolean } | null {
    // The pages show an Enter's paragraph, a copy of the one it was pressed in, at that one still.
    const split = st.split && s.origin === st.split ? st.split : null;
    const paragraph = split ? split.paragraph : s.paragraph;
    let from = s;
    while (split && from.made) from = from.made.from;
    // A join leaves the upper paragraph's number and what it is, in the file already or not; not where that was only
    // a break and goes, or ends a section, whose mark the lower one takes over.
    const join = st.joining && from.via === st.joining ? from.joined : undefined;
    if (join && (join.drop || o.layout.value?.sectionEnds?.includes(paragraph))) return null;
    return { paragraph, sure: join ? !!join.from : !!split };
  }

  /** Whether `s`, in which a key was pressed at `at`, is a list item: as told before, by the bar, or by the file in
   * the key's turn. A key whose paragraph is not told is not carried out (null). */
  function listed(s: Session, at: KeySpot): InList | Promise<InList> {
    if (!o.listKey || !o.inList) return false;
    const l = o.layout.value;
    if (ended?.at.aim === at.aim && ended.at.moved === at.moved && !s.joined && !s.origin) s.item ??= ended.item;
    ended = null;
    if (s.item && ed.onlyOwn(s.item.l, l)) return s.item.is;
    s.item = undefined;
    // Someone else's change moved it: its own writes know that, the page's caret does not.
    if (held.lost(s)) return false;
    // The caret is elsewhere by now: the list goes where the key was pressed.
    const by = ed.aims.current() ? tells(s) : null;
    if (!by) return "ask";
    const keep = (is: InList) => {
      if (typeof is === "boolean") s.item = { is, l };
      return is;
    };
    const told = o.inList(by.paragraph, by.sure);
    return told instanceof Promise ? told.then(keep) : keep(told);
  }

  return {
    listed,
    none,
    /** The key pressed at `at` took its paragraph out of the list. */
    end: (at: KeySpot) => void (ended = { at, item: none() }),
    /** Something else than these keys was done: the caret may be in another paragraph. */
    forget: () => void (ended = null),
  };
}
