/**
 * The place of the key the input queue is at (`caretAim`), for `useWordTyping`: the caret as long as it
 * stands where the key was pressed, else the place the key's aim kept, told in the pages shown now.
 */
import { watch } from "vue";
import { caretParagraphOffset, sameCaret, type DocCaret } from "./caretNav";
import { between, tellPlace, type Aim, type AimEnd } from "./caretAim";
import { caretFailure, caretToOffset } from "./paraOffset";
import { logWordRefusal } from "./refusalLog";
import type { TypingHeld } from "./typingHeld";
import type { Session, TypingCore } from "./typingSession";
import { caretOfOffset } from "./useWordEditView";
import type { Sel } from "./useWordSelection";
import type { DocxPageLayout } from "./types";

type At = { paragraph: number; offset: number };

/** Where a key goes: a caret, or with `range` the selection it replaces, in document order. */
export interface KeyPlace {
  caret: At;
  range: [At, At] | null;
  /** The page's caret at the start of the selection; none when the caret is elsewhere by now. */
  start?: DocCaret;
}

/** Longest wait for the page of the caret, ms. */
const READ_MS = 2000;

const byPlace = (a: At, b: At) => a.paragraph - b.paragraph || a.offset - b.offset;

export function typingAim(core: Pick<TypingCore, "o" | "ed" | "session" | "save" | "settle">, held: Pick<TypingHeld, "lost" | "loose">, timeout: number) {
  const { o, ed, session } = core;
  const { aims } = ed;
  /** The selection an action works on while the caret is elsewhere. */
  let away: Sel | null | undefined;

  /** The session the key goes on in: the one that has the caret, or the one of its own aim. */
  function typed(): Session | null {
    const s = session.value;
    const key = aims.who();
    if (!s?.owned) return s && s.aim === key && !aims.current(key) ? s : null;
    if (aims.current(key)) s.aim = key;
    return s;
  }

  /** The caret or the selection of the page. Not told: which one the page does not map. */
  function here(): KeyPlace | "caret" | "range" {
    // A caret on its way to these pages (its page is not read yet) is told already.
    const p = ed.pendingCaret.value;
    if (p && !p.anchor && p.version === o.layout.value?.fileVersion) return { caret: p, range: null };
    const r = o.range();
    // A page drawn without its lines shows nothing of the selection: that is not taken out unseen.
    if (r && o.unlined && Array.from({ length: r[1].page - r[0].page + 1 }, (_, i) => r[0].page + i).some(o.unlined)) return "range";
    const [a, b] = r?.map((c) => caretToOffset(o.textOf(c.page), c, o.fragmentsOf(c.page))) ?? [];
    if (r && (!a || !b)) return "range";
    const range: [At, At] | null = a && b ? [a, b] : null;
    if (range && range[0].paragraph !== range[1].paragraph) return { caret: range[0], range, start: r![0] };
    // A header row drawn again on the next page: the end the pages show first is behind the other in the text.
    if (range && range[0].offset > range[1].offset) return "range";
    const pos = o.caretPosition();
    if (!pos || pos.paragraph === null || pos.offset === null) return "caret";
    return { caret: { paragraph: pos.paragraph, offset: pos.offset }, range };
  }

  /** Waits for pages until `ask` is told; null when they do not come. */
  function until<T>(ask: () => T | undefined, limit = timeout): Promise<T | null> {
    const now = ask();
    if (now !== undefined) return Promise.resolve(now);
    return new Promise((resolve) => {
      const end = (v: T | null) => {
        stop();
        clearTimeout(timer);
        resolve(v);
      };
      const stop = watch([o.layout, () => o.lists?.value, ed.pendingCaret, ed.saving, () => o.answers?.count.value], () => {
        const v = ask();
        if (v !== undefined) end(v);
      });
      const timer = setTimeout(() => end(null), limit);
    });
  }

  function told() {
    const { place } = aims.who();
    const l = o.layout.value;
    const ends = place && l ? tellPlace(ed, l, place) : null;
    if (!ends || !l || !Array.isArray(place) || place[0] === place[1] || ed.onlyOwn(place[0].l, l)) return ends;
    // Someone else wrote into the selection: a key must not take out what the user has not read.
    return between(place[0].l, place) === between(l, ends) ? ends : null;
  }

  /** Where the next key goes, in the pages it was told in; null while that is not known. */
  function at(): (At & { l: DocxPageLayout; range: boolean; from?: number; to?: number }) | null {
    const l = o.layout.value;
    const p = aims.current() ? ed.pendingCaret.value : aims.who().place;
    /** `from`, `to`: what is selected, in one paragraph. */
    const told = (l: DocxPageLayout, focus: At, anchor: At | null) => {
      const one = !anchor || anchor.paragraph === focus.paragraph;
      const ends = one ? [focus.offset, (anchor ?? focus).offset] : [];
      return { l, paragraph: focus.paragraph, offset: focus.offset, range: !!anchor, ...(one ? { from: Math.min(...ends), to: Math.max(...ends) } : {}) };
    };
    if (Array.isArray(p)) return told(p[0].l, p[0], p[0] === p[1] ? null : p[1]);
    if (p) return l && p.version === l.fileVersion ? told(l, p, p.anchor ?? null) : null;
    const c = aims.current() ? o.caretPosition() : null;
    if (!l || c?.paragraph == null || c.offset === null) return null;
    const place = o.range() ? here() : null;
    if (typeof place === "string") return { l, paragraph: c.paragraph, offset: c.offset, range: true };
    const [a, b] = place?.range ?? [];
    return told(l, { paragraph: c.paragraph, offset: c.offset }, a && b ? (byPlace(a, { paragraph: c.paragraph, offset: c.offset }) ? a : b) : null);
  }

  /** The same for a key whose caret is elsewhere by now. */
  async function there(): Promise<KeyPlace | "caret"> {
    const ends = await until(told);
    if (!ends) return "caret";
    const [focus, anchor] = ends;
    const d = byPlace(focus, anchor);
    return { caret: focus, range: d ? (d < 0 ? [focus, anchor] : [anchor, focus]) : null };
  }

  /** `there` as carets of the pages, which are read for it. */
  function selection(): Promise<Sel | null> {
    return until(() => {
      const ends = told();
      const l = o.layout.value;
      if (!ends || !l) return ends && null;
      const at = ends.map((e) => {
        const c = caretOfOffset(l, e.paragraph, e.offset, o.textOf, o.fragmentsOf);
        if (c) return c;
        const { page } = e.frags.find((f) => e.offset >= f.start && e.offset <= f.end) ?? e.frags[e.frags.length - 1];
        if (o.unlined?.(page)) return "missing";
        o.readPage?.(page);
        return null;
      });
      if (at.includes("missing")) return null;
      return at[0] && at[1] ? { focus: at[0] as DocCaret, anchor: at[1] as DocCaret } : undefined;
    });
  }

  /** The caret a write left is on the pages shown, which were read for it. */
  const arrived = () => (ed.pendingCaret.value?.version === o.layout.value?.fileVersion || aims.waits() ? undefined : true);

  /** The caret or the selection of the page, once it is where it was put. */
  async function present(): Promise<KeyPlace | "caret" | "range"> {
    if (aims.waits()) await until(() => (aims.waits() ? undefined : true), READ_MS);
    if (!aims.current()) return there();
    return aims.waits() ? "caret" : here();
  }

  /** Runs an action where it was asked for. */
  async function run(job: () => Promise<unknown>): Promise<void> {
    if (aims.current() && !arrived()) await until(arrived, READ_MS);
    if (!aims.current()) away = await selection();
    else if (aims.waits()) away = null;
    try {
      await job();
    } finally {
      away = undefined;
    }
  }

  /** A caret key: moves the caret, or the place of the keys pressed after it. Where it goes to a page that is not
   * read, or asks the layout, the keys behind it wait for that too; if it does not come, no place is left for them.
   * Nor is there one on a page drawn without its lines, which is said at once. */
  async function nav(e: KeyboardEvent): Promise<void> {
    const asked = new Set<number | "answer">();
    for (const end = Date.now() + timeout; ; ) {
      const page = await navOnce(e);
      if (page === null) return;
      const there = () => (page === "answer" ? (o.answers?.pending() ? undefined : true) : page >= (o.layout.value?.pageCount ?? 0) || o.textOf(page)?.lined || o.unlined?.(page) ? true : void o.readPage?.(page));
      // It is there, and the key asked for it before: it would ask for ever.
      const again = asked.has(page) && there();
      asked.add(page);
      const unlined = page !== "answer" && !!o.unlined?.(page);
      if (!again && !unlined && Date.now() < end && (await until(there, end - Date.now()))) continue;
      if (unlined && aims.current() && ed.canEdit.value) ed.notify("word_edit_refused_unsupported", true);
      if (aims.current()) o.dropCaret?.();
      else aims.who().place = null;
      return;
    }
  }

  /** What the key needs first; null once it is done. */
  async function navOnce(e: KeyboardEvent): Promise<number | "answer" | null> {
    if (aims.current() && !arrived()) await until(arrived, READ_MS);
    if (aims.current()) {
      if (!aims.waits()) o.navKey(e);
      return aims.waits() ? null : (o.missing?.() ?? null);
    }
    const aim = aims.who();
    const from = await selection();
    const to = from && o.navFrom?.(from, e);
    const page = from ? (o.missing?.() ?? null) : null;
    if (page !== null) return page;
    const l = o.layout.value;
    if (!to || !l) return null;
    const end = (c: DocCaret): AimEnd | null => {
      const p = caretParagraphOffset(o.textOf(c.page), c, o.fragmentsOf(c.page));
      return p && { l, ...p, page: c.page };
    };
    const focus = end(to.focus);
    const anchor = sameCaret(to.focus, to.anchor) ? focus : end(to.anchor);
    aim.place = focus && anchor && [focus, anchor];
    return null;
  }

  /** ⌘X could not copy the selection: it stays. `more`: keys wait behind it. They would replace what the user
   * holds to be in the clipboard, so they go on at its end. */
  async function notCopied(more: boolean) {
    ed.notify("office_kept_copy_failed", true);
    if (!more) return;
    const s = typed();
    if (s?.range) Object.assign(s, { caret: Math.max(...s.range), range: null, before: undefined });
    else if (!s) {
      if (aims.waits()) await until(() => (aims.waits() ? undefined : true), READ_MS);
      await nav(new KeyboardEvent("keydown", { key: "ArrowRight" }));
    }
  }

  /** The text of `s` is on the pages: the keys of its aim still to come go where its caret is. */
  function settled(s: Session) {
    if (!s.aim || aims.current(s.aim) || s.range) return;
    s.aim.place = held.lost(s) ? null : { paragraph: s.paragraph, offset: s.caret, text: s.text, version: o.layout.value!.fileVersion };
  }

  /** No place for the key: a text that had one (`aimed`) is kept to copy, else the reason shows. */
  function refused(what: "caret" | "range", aimed: boolean): Session | null {
    if (what === "caret" && aimed) return held.loose("conflict");
    const caret = () => (aims.current() ? caretFailure(o.caretPosition(), o.textOf, o.fragmentsOf) : "place-not-told");
    logWordRefusal({ reason: "caret", detail: what === "range" ? "range-unmapped" : caret() });
    ed.notify(what === "range" ? "word_type_range_refused" : o.onUnlinedPage?.() ? "word_edit_refused_unsupported" : "word_edit_refused_caret", true);
    return null;
  }

  /** The caret is elsewhere since the keys of the session were pressed, and the last of them is done (the
   * next one is of `next`): what they typed is written now, as after a click. */
  async function letGo(next?: Aim) {
    const s = session.value;
    if (!s?.aim || s.owned || s.held || s.aim === next || aims.current(s.aim)) return;
    if (s.text !== s.saved) {
      await core.save();
      void ed.relayout();
    }
    core.settle();
  }

  return { typed, at, here, refused, letGo, place: () => (!aims.current() ? there() : aims.waits() ? present() : here()), run, nav, notCopied, settled, away: () => away };
}
