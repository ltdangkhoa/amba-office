/**
 * Typing at the caret in the Word page view: a click puts the caret in
 * the text and keys type there, as in Word. A hidden, focused textarea at the caret receives
 * the input (`beforeinput`, IME composition, paste); the paragraph being typed in is kept as a
 * local text model (a "session": its text, caret and links) and drawn over the painted page
 * (`typedDraw`) until the file has it and the new layout is painted.
 *
 * Writes go through `useWordEditor`: the text after ~200 ms without a key (and before Enter,
 * a join, an undo, a click elsewhere or the caret leaving the paragraph) as one undo step;
 * Enter splits the paragraph, Backspace at its start or Delete at its end joins it with the
 * neighbour. Keys, Enter, joins and undo run one after another in a queue; writes run beside
 * it, one after another, so keys typed while a write is on its way show at once.
 * The pages are laid out again as soon as a write lands (unless more text is waiting to be
 * written): the typed text stays drawn over the page until the new layout has every key
 * typed so far, so a layout that lands while the user types on moves nothing.
 *
 * Enter splits at once on screen: the new paragraph is a session right away and
 * takes keys while the file's split is written beside the queue (after the text before it);
 * until the pages are laid out again, the old paragraph is drawn as its parts, one below the
 * other with the paragraph's alignment (`PendingSplit`). A split the file refuses gives the
 * caret back to the paragraph it was pressed in; what was typed after it is kept (`typingHeld`).
 *
 * Joins, breaks and selections across paragraphs are removed at once as well (`typingJoin`);
 * only a join of a table cell's paragraphs across pages, or one
 * after an Enter not laid out yet, still waits for the file.
 *
 * The file's rules decide what may be typed where (`docx_check_paragraph`, asked when the
 * caret enters a paragraph): a refused paragraph shows why and takes no text; the caret still
 * moves. A read-only or busy file takes no text either. Text already typed when its write is
 * refused stays (`typingHeld`). An IME composition (Telex, VNI, kana,
 * macOS dead keys) shows underlined at the caret and is applied once, when it ends.
 */
import { computed, effectScope, onBeforeUnmount, shallowRef, triggerRef, watch } from "vue";
import type { DocxFragmentInfo } from "./types";
import { between, type Aim } from "./caretAim";
import { logWordRefusal } from "./refusalLog";
import { breakInside, cpLength, replaceRange, shiftBreaks, shiftLinks, touchesField, touchesLink, utf16ToCp } from "./typingModel";
import { extendsStep, joinBurst, lostHistory, type Burst } from "./typingBurst";
import type { WordEditStep } from "./wordEditStep";
import { shownAs, typedDraw } from "./typedDraw";
import { typedSpots } from "./typedSpot";
import { typingAim } from "./typingAim";
import { typingAway } from "./typingAway";
import { typingMoves } from "./typingMoves";
import { typingCaret } from "./typingCaret";
import { typingClose } from "./typingClose";
import { typingCompose } from "./typingCompose";
import { typingHeld } from "./typingHeld";
import { typingInput } from "./typingInput";
import { sessionAddress, storyFrom } from "./typingSure";
import { typingJoins } from "./typingJoin";
import { typingKeys } from "./typingKeys";
import type { WordTypingOptions } from "./typingOptions";
import type { Tried } from "./useWordList";
import { typingPaste } from "./typingPaste";
import { typingUndo } from "./typingUndo";
import { typingSeen } from "./typingSeen";
import type { Session, TypingCore } from "./typingSession";
import { caretToOffset } from "./paraOffset";
import { caretPlaces } from "./textChange";
import { paragraphBreaks, paragraphTexts } from "./wordDoc";

/** Idle time after the last key before the text is written and then laid out again, ms. Keys
 * of one burst still join one undo step and one revision (`typingBurst`), however
 * often it is written. */
export const SAVE_IDLE_MS = 50;
/** Longest wait for a layout before a queued key is dropped, ms. */
const FRESH_TIMEOUT_MS = 15000;
/** Times an action is asked for again as someone else changed the file. */
const MOST_TURNS = 5;

export function useWordTyping(o: WordTypingOptions) {
  const ed = o.editor;
  const session = shallowRef<Session | null>(null);
  const composition = shallowRef("");
  /** Layout versions showing paragraph indexes from before a split or join. */
  const blocked = new Set<string>();
  let queue: Promise<unknown> = Promise.resolve();
  let pending = 0;
  /** Keys and writes not worked off yet: until then nobody knows what there is to undo. */
  const atWork = shallowRef(0);
  let saveTimer: ReturnType<typeof setTimeout> | null = null;
  /** Writes, one after another (beside the input queue). */
  let saves: Promise<unknown> = Promise.resolve();
  let waiters: Array<() => void> = [];
  const st: TypingCore["pending"] = { split: null, joining: null };
  let chainIdle = true; // the write chain has nothing left to do
  let givenUp = 0; // texts kept because their write was refused: the writes behind one are given up
  let givingUp = false;
  /** Places where a key was not carried out: those behind it in the queue, pressed there too, are not either.
   * True: its pages did not come, or the file stayed busy; letters are kept to copy. */
  const halted = new Map<Aim, boolean>();
  let skipped = 0; // times the keys still in the queue were forgotten (`typingHeld`)

  const touch = () => triggerRef(session);
  const dead = (s: Session) => !!s.made?.failed || !!s.joined?.failed;
  function chain(job: () => Promise<unknown>) {
    const at = givenUp;
    const run = () => (at === givenUp ? job() : undefined);
    const mine = saves.then(run, run);
    saves = mine;
    chainIdle = false;
    atWork.value++;
    const idle = () => {
      atWork.value--;
      if (saves === mine) chainIdle = true;
    };
    void mine.then(idle, idle);
  }

  /** Typed text does not have its format yet. */
  const formatWaits = () => !!o.typedFormat?.()?.len;

  const end = typingClose({ closing: o.port.closing, dead, session, composition, busy: () => pending > 0 || formatWaits() || !!saveTimer || !chainIdle || ed.saving.value, round: () => round(), insert: (text) => insert(text), later: (text) => held.later(text), forget: () => held.reset(), inUse: (text) => (held.back(text), void o.layOut()) });
  const { unwritten, untaken } = end;

  /** Runs `job` after what was asked for before it, where the caret stood when it was (`aim`). */
  function enqueue(job: () => Promise<unknown> | unknown, aim = ed.aims.now()) {
    seen.look(aim, !pending && !session.value);
    pending++;
    atWork.value++;
    const [at, back] = [skipped, held.backs()];
    const run = async () => {
      if (at !== skipped) return;
      held.at(back);
      ed.aims.begin(aim);
      try {
        await aiming.letGo(aim);
        await job();
      } finally {
        await (pending === 1 ? aiming.letGo() : undefined);
        ed.aims.begin(null);
        held.at(null);
      }
    };
    queue = queue
      .then(run)
      .catch((e) => console.warn("Word typing step failed:", e))
      .finally(() => {
        atWork.value--;
        if (!--pending) halted.clear();
      });
    return queue;
  }

  /** The key the queue is at is not carried out. One behind it would write something else than what was
   * typed (a letter without the Backspace before it), so they stop here too; the reason shows. */
  function halt(keep = false) {
    if (pending && !stopped()) halted.set(ed.aims.who(), keep || !fresh());
  }
  const stopped = () => halted.has(ed.aims.who());
  /** A caret key stops with them, unless a text is kept: it moves out of that. */
  const halts = () => stopped() && !held.held();

  /** The shown layout has the file's newest text and today's paragraph indexes. */
  function fresh(): boolean {
    const l = o.layout.value;
    return !!l && !ed.saving.value && ed.layoutCurrent() && !blocked.has(l.fileVersion) && !st.split?.waiting && !st.joining?.waiting;
  }

  /** Whether the shown layout is from before the pending split. */
  function beforeSplit(): boolean {
    const l = o.layout.value;
    return !!st.split && !!l && (st.split.waiting > 0 || blocked.has(l.fileVersion));
  }

  /** Whether the shown layout is from before the pending join. */
  function beforeJoin(): boolean {
    const l = o.layout.value;
    return !!st.joining && !!l && (st.joining.waiting > 0 || blocked.has(l.fileVersion));
  }

  function waitFresh(): Promise<boolean> {
    if (fresh()) return Promise.resolve(true);
    // A text write waits for its layout: ask for it now.
    if (end.leaving()) void saves.then(() => o.layOut());
    else if (ed.relayoutDue()) void saves.then(() => ed.relayout());
    return new Promise((resolve) => {
      const timer = setTimeout(() => {
        waiters = waiters.filter((w) => w !== done);
        resolve(false);
      }, FRESH_TIMEOUT_MS);
      const done = () => {
        clearTimeout(timer);
        resolve(true);
      };
      waiters.push(done);
    });
  }

  /** As `waitFresh`; a write that still waits for the file is answered first: its text is kept, or the pages come after it. */
  async function pages(): Promise<boolean> {
    while (!(await waitFresh())) {
      if (chainIdle) return false;
      await saves;
      if (held.held()) return false;
    }
    return true;
  }

  function layoutText(paragraph: number): string | null {
    const l = o.layout.value;
    return l ? (paragraphTexts(l).get(paragraph)?.text ?? null) : null;
  }

  /** The fragments of `paragraph` in the shown layout (indexed once per layout). */
  function paraFrags(paragraph: number): DocxFragmentInfo[] {
    const l = o.layout.value;
    return l ? (paragraphTexts(l).get(paragraph)?.frags ?? []) : [];
  }

  /** Drops a session whose caret was given up once the page shows its text. */
  function settle() {
    if (st.split && !beforeSplit()) {
      st.split = null;
      touch();
    }
    if (st.joining && !beforeJoin()) {
      st.joining = null;
      touch();
    }
    const s = session.value;
    held.locate();
    if (s && !s.owned && s.text === s.saved && fresh() && layoutText(s.paragraph) === s.text) {
      // Only the focus went: the page's caret takes over from here.
      if (s.left === ed.aims.moves() && !held.lost(s) && !toPage(s)) ed.pendingCaret.value = { paragraph: s.paragraph, offset: s.caret, version: o.layout.value!.fileVersion };
      aiming.settled(s);
      seen.keep(s);
      session.value = null;
    }
    if (fresh()) {
      const w = waiters;
      waiters = [];
      w.forEach((f) => f());
    }
  }
  // Outlives the component: what was typed last may still wait for a layout (`finish`).
  const life = effectScope(true);
  life.run(() => watch([o.layout, () => ed.saving.value], settle));

  // The file's answer for the caret's paragraph is asked as soon as the caret lands there, so
  // the first key starts typing in the frame it is pressed, not one round trip to the host later.
  watch(
    () => {
      if (session.value?.owned || !ed.canEdit.value || !fresh()) return null;
      const p = o.caretPosition()?.paragraph;
      return p == null ? null : `${o.layout.value?.fileVersion}\n${p}`;
    },
    (key) => {
      const p = key === null ? null : o.caretPosition()?.paragraph;
      if (p != null) void ed.check(p, layoutText(p) ?? "");
    },
  );

  /** The session where the key was pressed (`typingAim`), started (after the file's check) when there is none; a
   * selection across paragraphs is removed first. A changed or busy file does not stop the key,
   * nor one that does not say: its write finds out, and what was typed is kept. `aimed`: text typed while
   * there was a caret; gone since, it is kept to copy. */
  async function ensure(aimed = false): Promise<Session | null> {
    if (stopped()) return aiming.typed()?.held ? aiming.typed() : aimed && halted.get(ed.aims.who()) ? held.loose("failed") : null;
    if (aiming.typed()) return aiming.typed();
    if (held.inTheWay()) return aimed ? held.loose("failed") : null;
    // Kept meanwhile for the letters of this very place: this key is the first of them.
    if (!(await pages())) return aiming.typed()?.held ? aiming.typed() : aimed ? held.loose("failed") : null;
    if (aiming.typed()) return aiming.typed();
    if (held.inTheWay()) return null;
    const at = aiming.place();
    const to = at instanceof Promise ? await at : at;
    if (typeof to === "string") return aiming.refused(to, aimed);
    const { caret: pos, range: ends } = to;
    if (ends && ends[0].paragraph !== ends[1].paragraph) {
      const cut = await joins.deleteRange(to.start, ends);
      return cut && seen.start(cut, ends[0].paragraph, ends[1].paragraph, true);
    }
    const text = layoutText(pos.paragraph) ?? "";
    const range: [number, number] | null = ends && [ends[0].offset, ends[1].offset];
    const sure = held.sure();
    const answer = await ed.check(pos.paragraph, text);
    if (!answer.ok && answer.error.kind !== "conflict" && answer.error.kind !== "busy") {
      ed.showError(answer.error);
      return null;
    }
    const { links, fields = [] } = answer.ok ? answer : { links: [] };
    const breaks = paragraphBreaks(o.layout.value!).get(pos.paragraph) ?? [];
    session.value = { sure, story: storyFrom(sure.layout, pos.paragraph), paragraph: pos.paragraph, saved: text, text, caret: pos.offset, range, links: utf16ToCp(text, links), fields: utf16ToCp(text, fields), breaks, owned: ed.aims.current(), aim: ed.aims.who() };
    return seen.start(session.value, pos.paragraph, pos.paragraph, !!ends);
  }

  /** Whether keys may change the file now. A busy file takes them all: they wait together, or the end of
   * a word would be written without its start. */
  function writable(): boolean {
    if (ed.editable.value && !ed.locked.value) {
      if (held.refusing()) return false;
      held.wait();
      return true;
    }
    // A locked file answers a blocked key with the lock hint, once (the editor's `notify`).
    if (ed.locked.value) ed.notify("canvas_edit_busy_notice", true);
    return false;
  }

  /** Applies `[a, b)` → `insert` to the session (refused across a link's edge, into a field or
   * across a break: the keys behind it stop). */
  function edit(s: Session, a: number, b: number, insert: string): boolean {
    const done = change(s, a, b, insert);
    if (!done) halt();
    return done;
  }

  function change(s: Session, a: number, b: number, insert: string): boolean {
    const [lo, hi] = a <= b ? [a, b] : [b, a];
    if (touchesLink(s.links, lo, hi)) {
      logWordRefusal({ reason: "link", detail: "view-across-link-edge" });
      ed.notify("word_edit_refused_link", true);
      return false;
    }
    if (touchesField(s.fields, lo, hi)) {
      logWordRefusal({ reason: "field", detail: "view-into-field" });
      ed.notify("word_edit_refused_field", true);
      return false;
    }
    if (breakInside(s.breaks, lo, hi) || (s.going ?? []).some((g) => g.at > lo && g.at < hi)) {
      ed.notify("word_type_break_inside", true);
      return false;
    }
    const next = replaceRange(s, lo, hi, insert);
    const n = cpLength(insert);
    s.links = shiftLinks(s.links, lo, hi, n);
    if (s.fields) s.fields = shiftLinks(s.fields, lo, hi, n);
    s.breaks = shiftBreaks(s.breaks, lo, hi, n);
    for (const g of s.going ?? []) g.at = shiftBreaks([g.at], lo, hi, n)[0];
    s.text = next.text;
    unwritten.add(s);
    s.caret = next.caret;
    s.range = null;
    // The caret an edit leaves at a break's offset stands before the break (text typed or
    // deleted up to it), so Backspace there takes the letter, not the break.
    s.before = s.breaks.includes(s.caret) ? s.caret : undefined;
    touch();
    if (s.held) {
      held.edited(s);
      return true;
    }
    scheduleSave();
    o.afterEdit?.({ paragraph: s.paragraph, at: lo, inserted: n, removed: hi - lo, text: s.text });
    return true;
  }

  function scheduleSave() {
    if (saveTimer) clearTimeout(saveTimer);
    saveTimer = setTimeout(() => {
      saveTimer = null;
      void save();
    }, o.port.saveIdleMs ?? SAVE_IDLE_MS);
  }

  /** Writes the session's unsaved text (or only `upto`, its text when a paste began) as an undo
   * step of its burst; resolves once every write asked for so far is done. Runs beside the input
   * queue: keys go on while it is written. */
  function save(upto?: string): Promise<void> {
    if (saveTimer) {
      clearTimeout(saveTimer);
      saveTimer = null;
    }
    const s = session.value;
    const burst = s?.burst;
    chain(() => write(s, burst, upto));
    // Laid out again as soon as the write lands; a write still to come lays out after itself.
    const mine = saves;
    void mine.then(() => (saves === mine && !saveTimer ? ed.relayout() : undefined));
    return saves.then(() => undefined);
  }

  /** Writes `s`'s unsaved text, or `upto` (never a paragraph made by a refused split or join),
   * as a step of `burst`, the burst its keys were typed in. */
  async function write(s: Session | null, burst: Burst | undefined = s?.burst, upto?: string) {
    const text = upto ?? s?.text;
    // Text after a refused split or join is dropped, the reason shown; a view going away keeps it.
    if (s?.held) return;
    if (s && dead(s) && !end.leaving()) unwritten.delete(s);
    if (!s || dead(s) || text === undefined || text === s.saved) return;
    const before = s.saved;
    // The page caret goes where the session's caret is once the write is done. Where the diff
    // alone would put the typed text elsewhere (a space typed after a word a space follows), the
    // caret is sent: the text goes next to the character it was typed after.
    const typedAt = upto === undefined && caretPlaces(before, text, s.caret) ? s.caret : undefined;
    const taken = ed.noteTaken();
    const off = held.off(s);
    const res = await held.tried(() => ed.writeText(s.paragraph, before, text, () => (session.value === s && s.owned ? s.caret : null), true, typedAt, burst?.id, sessionAddress(s)), off, s);
    if (res) {
      const step: WordEditStep = { kind: "text", paragraph: s.paragraph, before: res.previous, after: res.text, revision: res.revisionId };
      if (lostHistory(burst, step)) ed.notify("word_type_not_in_history", true);
      // A later write of the burst moved its revision on: its step ends here (one undo).
      if (s.typedOver || !extendsStep(burst, step)) {
        const onto = joinBurst(burst, step);
        ed.push(step, s.typedOver ? s.cutStep : onto);
      }
      s.typedOver = false;
      s.saved = text;
    } else if (ed.noteTaken() > taken) {
      // A deletion over a note reference: the note handler writes it. The session keeps its
      // text on the page until that layout arrives (the caret would jump back otherwise).
      if (session.value === s) s.saved = text;
    } else if (off() || held.hold(s)) {
      return;
    } else if (session.value === s) {
      // A deletion the file does not take: the file's text stays, the reason shows.
      session.value = null;
      held.rescue();
    }
    if (s.text === s.saved || (!res && !end.leaving())) unwritten.delete(s);
    touch();
  }

  /** Gives the caret back to the page: saved, then the page caret at the session's place. Text that
   * could not be saved keeps the caret. */
  async function leave(): Promise<boolean> {
    await save();
    if (held.tookBack()) return false;
    const s = session.value;
    if (s?.held) return false;
    if (!s) return fresh() || (await waitFresh());
    const [ours, at] = [caretOf(s), ed.aims.moves()];
    if (s.owned && !s.range) s.left = at;
    s.owned = false;
    if (!(await waitFresh())) return false;
    // Else the page caret went with its paragraph (`useCaretFollow`), or was put elsewhere.
    if (ours && at === ed.aims.moves() && !held.lost(s)) toPage(s);
    aiming.settled(s);
    seen.keep(s);
    if (session.value === s) session.value = null;
    return true;
  }

  /** Whether the page already shows the session's text where its caret is. */
  function caughtUp(s: Session): boolean {
    return s.text === s.saved && !composition.value && fresh() && layoutText(s.paragraph) === s.text && held.shownAt(s) === s.paragraph;
  }

  const core: TypingCore = {
    o,
    ed,
    session,
    composition,
    blocked,
    pending: st,
    touch,
    dead,
    settle,
    save,
    write,
    chain,
    halt,
    beforeSplit,
    beforeJoin,
    shown: (s) => shownAs(core, s),
    shownAt: (s) => held.shownAt(s),
    caughtUp,
    layoutText,
    paraFrags,
    versions: () => [o.layout.value?.fileVersion ?? "", ...ed.ownVersions()],
    scheduleSave,
    waitFresh,
    tried: (call, s) => held.tried(call, undefined, s),
    sure: () => held.sure(),
    sent: () => held.sent(),
    hold: (s, w) => held.hold(s, w),
    why: () => held.why(),
    mayJoin: (s, dir, text) => seen.mayJoin(s, dir, text),
    joinedSeen: (s, dir, text) => seen.joined(s, dir, text),
    rescue: () => held.rescue(),
  };
  const held = typingHeld({ core, leaving: end.leaving, unwritten, untaken, skip: () => skipped++, enqueue, leave, giveUp, at: () => aiming.at(), certain: () => away.certain(), toCaret: (s, at) => away.toCaret(s, at) });
  ed.held.value = held.bar;
  const { toPage, syncPage, caretOf, holdsCaret, aimed } = typingCaret(core, held);
  const aiming = typingAim(core, held, FRESH_TIMEOUT_MS);
  const draw = typedDraw(core);
  life.run(draw.asking);
  const pointer = typedSpots(core, draw.pageFor);
  const away = typingAway(core, held, aiming, draw.pageFor);
  const seen = typingSeen(core, aiming.here);
  const joins = typingJoins(core);

  /** The writes not sent yet, and what is drawn for them, are given up with the text of the one
   * the file refused; so is a format that waited for that text. */
  function giveUp() {
    givenUp++;
    if (saveTimer) clearTimeout(saveTimer);
    saveTimer = null;
    st.split = st.joining = null;
    givingUp = true;
    o.afterEdit?.({ paragraph: -1, at: 0, inserted: 0, removed: 0, text: "" });
    givingUp = false;
  }

  // ─── Input ───

  /** The session for a key, with a selection across paragraphs already removed (`cut`); null: the keys behind it stop. */
  async function target(aimed = false) {
    const t = await take(aimed);
    if (!t) halt();
    return t;
  }

  async function take(aimed = false): Promise<{ s: Session; cut: boolean } | null> {
    const s = await ensure(aimed);
    if (!s) return null;
    const cut = !!s.cut;
    s.cut = false;
    return { s, cut };
  }

  /** Runs `job` in the turn of a key, with what was typed written and the caret on the page; false: that did not come. */
  async function onPage(job: () => Promise<unknown>): Promise<boolean> {
    if (!(await leave())) return false;
    session.value = null;
    await aiming.run(job);
    return true;
  }
  async function formatted(): Promise<boolean> {
    if (!(await leave())) return false;
    session.value = null;
    await act(async () => o.writeFormat?.());
    return true;
  }

  const { spot, insert, remove, enter, forget } = typingInput({
    core, end, held, aiming, seen, joins, aimed, writable, enqueue, target, edit, leave, save, write,
    formatted,
    act: (job) => act(job),
    carried: (change) => onPage(async () => o.holdFormat?.(change)),
    unschedule: () => {
      if (saveTimer) clearTimeout(saveTimer);
      saveTimer = null;
    },
    moved: () => moves.spot().moved,
    givenUp: () => givenUp,
    more: () => pending > 1,
  });
  const paste = typingPaste({ core, held, untaken, leaving: end.leaving, writable, insert, edit, aimed, spot, exclusive: (job, from) => queued(() => aiming.run(() => ed.waiting(sent, job)), from), givenUp: () => givenUp });

  const moves = typingMoves({ core, held, aiming, away, enqueue, leave, halts, halt, run: (job) => act(job), syncPage, between: () => !!(st.split || st.joining), insert });
  const { step, nav } = moves;

  const compose = typingCompose({ ed, session, end, composition, dead, writable, enqueue, target: take, insert });

  /** The user clicked elsewhere or the input lost the focus: write what was typed. */
  function release() {
    const s = session.value;
    // The next key may find another paragraph there.
    if (!s) return void (pending ? enqueue(forget) : forget());
    if (s.owned) Object.assign(s, { left: s.range ? undefined : ed.aims.moves(), aim: ed.aims.now() });
    s.owned = false;
    pointer.release();
    composition.value = "";
    touch();
    void enqueue(async () => {
      forget();
      await save();
      void ed.relayout();
    }).then(settle);
  }

  const steps = typingUndo({
    ed, session, held, enqueue: (job) => enqueue(() => (forget(), job())), leave, stopped,
    acted: () => moves.acted(),
    spot: () => moves.spot(),
    act: (step) => act(step, false),
    asks: () => asks > 0,
    asked: (job) => asked(job),
    goOn: () => halted.clear(),
    quiet: () => !pending && !saveTimer && chainIdle,
    saves: () => saves,
  });

  /** False only when it is certain that ⌘Z has nothing to take back, with all that was typed written. */
  const canUndo = computed(() => {
    const s = session.value;
    return ed.undoStack.value.length > 0 || atWork.value > 0 || ed.saving.value || !!composition.value || (!!s && (!!s.held || s.text !== s.saved));
  });
  /**
   * An undo or a redo is on its way, so there may be something to redo after it. Typing alone never makes any: a value
   * that went on and off with every key would draw and measure the toolbar twice for each.
   */
  const stepping = shallowRef(false);
  const busy = () => atWork.value > 0 || ed.saving.value;
  watch(busy, (on) => on || (stepping.value = false), { flush: "sync" });
  const stepOf = (go: () => void) => () => {
    go();
    if (busy()) stepping.value = true;
  };
  const [undo, redo] = [stepOf(steps.undo), stepOf(steps.redo)];
  const canRedo = computed(() => ed.redoStack.value.length > 0 || stepping.value);

  const onKey = typingKeys({ ed, session, idle: () => pending === 0 && !ed.pendingCaret.value, insert, remove, enter, release, undo, redo, step, nav: (e) => void nav(e) });

  /** A paste's write waits for a busy file as a key's does; not carried out, the keys behind it are kept. */
  const sent: Tried = async (call) => {
    const res = await held.tried(call);
    if (!res && ed.refusal()?.kind === "busy") halt(true);
    return res;
  };
  /** Someone else changed the file while the action the queue is at waited for it; "file": the pages do not show that yet. */
  let moved: "pages" | "file" | null = null;
  /** The same for an action, which is asked for again on the new pages: the rest of it is not written on the old ones. */
  const acted: Tried = async (call) => {
    if (moved) return null;
    const res = await held.tried(call, undefined, undefined, (shown) => (moved = shown ? "pages" : "file"));
    if (!res && !moved && ed.refusal()?.kind === "busy") halt(true);
    return res;
  };

  /** What an action works on, as the pages show it: the text selected, or that of the caret's paragraph. */
  function under(): string | null {
    const l = o.layout.value;
    const r = o.range();
    if (!l) return null;
    if (!r) {
      const p = o.caretPosition()?.paragraph;
      return p == null ? "" : `caret ${layoutText(p)}`;
    }
    const ends = r.map((c) => caretToOffset(o.textOf(c.page), c, o.fragmentsOf(c.page)));
    return ends[0] && ends[1] ? `text ${between(l, [ends[0], ends[1]])}` : null;
  }

  /** Runs an action where it was asked for. When someone else changed the file while its write waited, it is
   * run again at its place on the new pages; where the text there is another one now (`placed`: that matters), it is
   * dropped with the reason, and the keys behind it are kept. */
  async function act(job: () => Promise<unknown>, placed = true): Promise<void> {
    let was: string | null = null;
    for (let turn = 0; ; turn++) {
      moved = null;
      let same = true;
      await aiming.run(async () => {
        const now = placed ? under() : "";
        if (turn && (now === null || now !== was)) return void (same = false);
        was = now;
        await ed.waiting(acted, job);
      });
      const how = moved as "pages" | "file" | null;
      if (same && !how) return;
      if (same && (placed || how === "pages") && turn < MOST_TURNS && !end.leaving() && !held.tookBack()) {
        const notice = ed.notice.value;
        if ((how === "pages" || (await o.layOut()) === true) && (await pages())) {
          if (how === "file" && ed.notice.value === notice && notice?.text === "canvas_edit_conflict") ed.notice.value = null;
          continue;
        }
      }
      moved = null;
      ed.notify("canvas_edit_conflict", true);
      return halt(true);
    }
  }

  let asks = 0; // actions and undos of the user not worked off yet
  const asked = <T>(job: () => Promise<T>) => (asks++, job().finally(() => asks--));
  /** Runs `job` in the input queue once what was typed is written and laid out (the page
   * caret then at the typing caret): the format bar's writes. `own` false: it is no action of the user's;
   * `writes`: whether it would be an undo step; `typed`: right behind letters the page does not show. */
  function exclusive(job: () => Promise<unknown>, from?: Aim, own = true, writes: (typed: boolean) => boolean = () => true): Promise<unknown> {
    moves.acted();
    const spot = moves.spot();
    const run = () => queued(() => act(job), from, () => {
      if (own && writes(held.typedAt(spot))) held.missed();
      held.stays(spot);
    });
    return own ? asked(run) : run();
  }
  /** Tab in a table or a list, which is an action until its turn has come. */
  const tab: typeof moves.tab = (...a) => {
    asks++;
    const done = moves.tab(...a);
    void enqueue(() => void asks--);
    return done;
  };
  /** The same for a paste, which types on at the place of the keys around it; `not`: it is not carried out. */
  function queued(job: () => Promise<unknown>, from?: Aim, not?: () => void): Promise<unknown> {
    if (givingUp) return Promise.resolve();
    return enqueue(async () => {
      forget();
      if (stopped() || held.inTheWay() || !(await leave())) return (not?.(), halt());
      session.value = null;
      await job();
    }, from);
  }

  /** Forgets everything (another file is shown). */
  function reset() {
    if (saveTimer) clearTimeout(saveTimer);
    saveTimer = null;
    session.value = null;
    composition.value = "";
    blocked.clear();
    st.split = st.joining = null;
    held.reset();
    draw.reset();
    end.clear();
  }

  /** One round of the input queue and the write chain (`typingClose`). */
  async function round(): Promise<boolean> {
    await enqueue(() => save());
    if (formatWaits() && end.leaving() && !held.held()) await enqueue(formatted);
    const [q, w] = [queue, saves];
    await Promise.allSettled([q, w]);
    // A write asked for beside the queue (a tracked change taken): the file is still to be written.
    await ed.settled();
    return queue === q && saves === w && !saveTimer;
  }

  /** The view goes away: a write that waits for the file is tried once more, now. */
  function finish(window = false) {
    const last = end.finish(window);
    if (last) held.wake();
    return last;
  }

  // A closed window skips onBeforeUnmount: its close request saves (project windows).
  o.port.closing.onWindowClose(() => finish(true));
  onBeforeUnmount(() => {
    const last = finish();
    if (last) void last.then(() => life.stop());
    else life.stop();
  });

  return {
    session,
    composition,
    onKey,
    /** A caret key, made once the page it needs is read. */
    nav,
    insert,
    paste,
    remove,
    enter,
    ...compose,
    release,
    /** The typed text for the pointer (`useWordSelection`). */
    pointer,
    undo,
    redo,
    canUndo,
    canRedo,
    exclusive,
    /** The action the queue is at was not written: it is run again on the new pages. */
    moved: () => !!moved,
    tab,
    walking: moves.walking,
    reset,
    finish,
    leaving: end.leaving,
    patchFor: draw.patchFor,
    caretFor: draw.caretFor,
    flush: () => enqueue(() => save()),
    relayoutDue: () => ed.relayoutDue(),
    holdsCaret,
    /** Kept text takes no keys while another writer is at work: no caret is drawn. */
    paused: held.paused,
    /** Where the action the queue is at was asked for, when the caret is elsewhere by now (`keyCaret`). */
    away: aiming.away,
    /** The session holds keys its last answered write did not have (its caret is ahead of it). */
    typedAhead: () => !!session.value?.owned && session.value.text !== session.value.saved,
    /** Typed text is waiting to be written or on its way (its layout follows the write). */
    writing: () => !!saveTimer || ed.saving.value || (!!session.value && !session.value.held && session.value.text !== session.value.saved),
    idle: () => queue,
  };
}
