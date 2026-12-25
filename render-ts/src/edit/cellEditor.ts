/**
 * The headless cell editor session of a grid: opening an editor on the active cell, its draft,
 * Excel's two editor modes, the keys inside it and on the grid, and the commit that writes the
 * typed input through an `EditHistory` and records an undo step. Framework-free: the state is
 * plain data replaced on every change and announced through `onChange`, so a host can mirror it
 * into its own store; focus, the selection move, validation and the optimistic preview go
 * through callbacks. The host renders the editor (an input over the cell, a formula bar) and
 * sends its keys here.
 *
 * Excel's two editor modes: **enter** (started by typing) — arrow keys commit and move the
 * active cell one step; **edit** (F2, double-click, a click inside the editor) — Left/Right move
 * the caret, Home/End go to the line's ends, Up/Down move between lines and never leave the
 * cell. F2 toggles between them. Enter/Tab commit and move (Shift: the other way), Esc cancels,
 * Alt+Enter and Ctrl+Enter (not Cmd) insert a line break. Nothing is done while an IME composes.
 *
 * A commit writes nothing when the input did not change; open parentheses of a formula are
 * closed first. A host validation may refuse the value: the editor then stays open on the typed
 * text. The undo step reverts the edit's revision (the file exactly as it was) when the write
 * made one, else writes the previous input back (with the number format a typed date replaced).
 */
import type { CellSource } from "../grid/cellSource.js";
import { cellA1 } from "../grid/sheetLayout.js";
import { caretAction, CARET_KEYS } from "./editorCaret.js";
import { goesOn, type CellEditorKey } from "./cellEditorKeys.js";
import { EDIT_SESSION_ATTR, type CellEditor, type CellEditorOptions, type CellEditorState, type CellEditorVerdict, type Commit, type EditingCell, type EditMove, type EditorOrigin, type EditorTextField, type KeptText, type OwedCellText } from "./cellEditorTypes.js";
import { inputOf } from "./cellInput.js";
import { closeFormula } from "./formulaRefs.js";
import { editErrorOf } from "./editTransport.js";
import { IDLE_WAIT_MS, type CommitResult, type CommitTurn, type EditHistory, type EditStep } from "./editHistory.js";
import { numbersOf, plainNumberText, readTyped, sameNumbers, type NumberLocale } from "./numberLocale.js";
import { createQueuedPreview } from "./queuedPreview.js";
import { storedFormula } from "./typedFormula.js";
import { createTextTracks, sameInput, touched, type TextTrack, type TrackedText } from "./textTracks.js";

export { EDIT_SESSION_ATTR } from "./cellEditorTypes.js";
export type { CellEditor, CellEditorOptions, CellEditorState, CellEditorVerdict, EditingCell, EditMove, EditorMode, EditorOrigin, EditorTextField, KeptText, OwedCellText } from "./cellEditorTypes.js";
export { goesOn, standbyIgnores, standbyKey, type CellEditorKey } from "./cellEditorKeys.js";

/** A typed text with the signs it was typed with. */
type Typed = { value: string; numbers?: NumberLocale };

const STEPS: Record<Exclude<EditMove, null>, [number, number]> = { down: [1, 0], up: [-1, 0], right: [0, 1], left: [0, -1] };
const ARROWS: Record<string, Exclude<EditMove, null>> = { ArrowUp: "up", ArrowDown: "down", ArrowLeft: "left", ArrowRight: "right" };

function textField(target: unknown): EditorTextField | null {
  const el = target as EditorTextField | null | undefined;
  return el && typeof el.selectionStart === "number" ? el : null;
}

export function createCellEditor<K extends CellEditorKey = CellEditorKey>(o: CellEditorOptions<K>): CellEditor<K> {
  const h = o.history;
  let s: CellEditorState = { editing: null, draft: "", mode: "edit", origin: "cell", checking: false, kept: [] };
  /** Commits not finished, in order. */
  const commits: Commit[] = [];
  let kept: Commit[] = [];
  /** Kept texts to say in the next notice: their cell cannot be opened now. */
  let unseen: Commit[] = [];
  /** The cell opened while a commit was being written: it, too, is kept when it is refused. */
  let openedEarly: EditingCell | null = null;
  let conflictsThen = 0;
  /** `outsideChanges` when the open cell was opened. */
  let outsideThen = 0;
  /** The grid goes away (`leave`). */
  let going = false;
  /** The check the open editor waits for. */
  let pending: { cell: EditingCell; file: string | undefined; sheet: string; value: string; move: EditMove; verdict: Promise<CellEditorVerdict> } | null = null;
  /** The write in flight belongs to a commit and moves no cell. */
  let cellsStay = false;
  /** Texts written since the shown layout was read: a formula shows its old value until the reload. */
  let written = { version: undefined as string | undefined, texts: new Map<string, Typed>() };
  /** The layout shown when the last text was written is older than it. */
  let behind = false;
  /** The open cell's track; `at` where another version of the sheet put it, `back` the text that came back into it, `numbers` the signs its text is written with, `lost` when nobody knew its cell and the user went to one. */
  let mine: { id?: number; track: TextTrack; at?: { sheet: string; row: number; col: number }; back?: string; lost?: boolean; numbers?: NumberLocale } | null = null;
  const listeners = new Set<(s: CellEditorState) => void>();

  function set(patch: Partial<CellEditorState>) {
    s = { ...s, ...patch };
    for (const fn of [...listeners]) fn(s);
  }

  const readOnly = () => (o.readOnly ? o.readOnly() : h.readOnly());

  const placeOf = (sheet: string | undefined, c: { row: number; col: number }) => JSON.stringify([o.file?.(), sheet, c.row, c.col]);
  let ids = 0;
  /** The texts whose cell is this one for certain: the address of a lost one says nothing. */
  const of = (list: Commit[], c: { row: number; col: number }, sheet = o.sheetName()) => list.filter((x) => !x.track.lost && x.file === o.file?.() && x.sheet === sheet && x.cell.row === c.row && x.cell.col === c.col);

  /** The signs a number is typed with now; undefined when the host does not say. */
  const signs = () => (o.locale ? numbersOf(o.locale()) : undefined);
  /** `numbers`, where they are not the signs of now: the write says how its text is meant. */
  const otherSigns = (numbers: NumberLocale | undefined) => {
    const now = signs();
    return numbers && now && !sameNumbers(numbers, now) ? { numbers } : {};
  };
  /** `text` as it is typed with the signs of now. */
  function inputNow({ value, numbers }: Typed): string {
    const now = signs();
    const n = now && otherSigns(numbers).numbers ? readTyped(value, numbers!) : null;
    return n === null ? value : plainNumberText(n, now!);
  }
  /** `text` as it is written: a formula in the form the file has it in, with the parentheses it left open closed. */
  function asWritten({ value, numbers = signs() }: Typed): string {
    const text = closeFormula(value);
    return numbers ? storedFormula(text, numbers) : text;
  }
  /** Whether a typed text puts into a cell what `input`, a text with the signs of now, does. */
  function sameTyped(t: Typed, input: string): boolean {
    const value = asWritten(t);
    if (!otherSigns(t.numbers).numbers || value.startsWith("=")) return sameInput(value, asWritten({ value: input }));
    const a = readTyped(value, t.numbers!);
    // A date with other signs can be another day: in doubt no.
    return a === null ? sameInput(value, input) && !/\d/.test(value) : a === readTyped(input, signs()!);
  }

  /** The cell's input. The tiles may still hold the one before a commit. */
  function inputAt(row: number, col: number): string {
    const sheet = o.sheetName();
    const last = of(commits, { row, col }).pop();
    if (last) return inputNow(last);
    const text = h.layoutBehind() && written.version === h.baseVersion() ? written.texts.get(placeOf(sheet, { row, col })) : undefined;
    return text ? inputNow(text) : inputOf(o.cellAt(row, col));
  }

  /** What the commits on their way to a cell replace. */
  const replaced = (c: { row: number; col: number }) => of(commits, c).map((x) => x.original);

  function open(initial?: string, from: EditorOrigin = "cell"): boolean {
    if (!o.editable() || readOnly() || s.editing || going) return false;
    if ((h.state().saving && !cellsStay) || h.replaying() || commits.some((c) => c.grow)) {
      o.notify?.("canvas_edit_busy_notice");
      return false;
    }
    const a = o.active();
    // One a rule refused comes back by itself.
    const waiting = initial === undefined && of(kept, a).find((c) => !c.byRule);
    if (waiting) return putBack(waiting, true);
    const original = inputAt(a.row, a.col);
    set({
      origin: from,
      editing: { row: a.row, col: a.col, original, sheet: o.sheetName() },
      draft: initial ?? original,
      mode: initial === undefined ? "edit" : "enter",
    });
    mine = { track: tracks.start(o.sheetName() ?? "", a, [original, ...replaced(a)]), numbers: signs() };
    openedEarly = commits.length ? s.editing : null;
    conflictsThen = h.conflicts();
    outsideThen = h.outsideChanges();
    return true;
  }

  /** What the open editor writes. */
  function input(): string {
    return asWritten({ value: s.draft, numbers: mine?.numbers });
  }

  function setDraft(draft: string) {
    set({ draft });
  }

  /** The open cell is given up: its check decides nothing any more. */
  function dropCheck() {
    pending = null;
    if (s.checking) set({ checking: false });
  }

  function onEditorPointer() {
    if (s.editing) set({ mode: "edit" });
  }

  function cancel() {
    dropCheck();
    set({ editing: null });
    o.focusGrid();
    reopenKept();
  }

  // ─── Texts that were not written ───

  function setKept(list: Commit[]) {
    kept = list;
    set({ kept: list.map((c) => ({ id: c.id, sheet: c.sheet, row: c.cell.row, col: c.cell.col, value: c.value, original: c.original, waits: !!c.waits, lost: !!c.track.lost, ...(c.numbers ? { numbers: c.numbers } : {}) })) });
  }
  const keptOf = (t: KeptText) => kept.find((c) => c.id === t.id);

  /** One notice for all: a second one would replace the first. */
  function sayUnseen() {
    if (!unseen.length) return;
    const error = unseen.map((c) => `${c.sheet}!${cellA1(c.cell.row, c.cell.col)}: ${c.value}`).join("; ");
    unseen = [];
    o.notify?.("canvas_edit_failed", { error });
  }

  /** `stops`: the commits behind it are not written either. */
  function keep(c: Commit, stops: boolean) {
    // Typed again since: the newer text counts, over what the file still holds.
    const newer = tracks.sure(c.track, c.sheet) ? of(commits, c.cell, c.sheet).find((n) => n.id > c.id && (n.typed || !stops) && tracks.sure(n.track, n.sheet)) : undefined;
    if (newer) return void (newer.original = c.original);
    // In another file its cell does not exist: the text is only shown.
    if (c.file !== o.file?.()) return void unseen.push(c);
    // One tried again comes back first.
    setKept(c.cell.kept && !c.waited ? [c, ...kept] : [...kept, c]);
    if (c.waits) return;
    // Not back in its cell at once: said, since its check showed the user nothing.
    if (c.sheet !== o.sheetName() || (c.verdict && s.editing && !c.said)) unseen.push(c);
  }

  /** Whether a text goes back into its cell unasked. After Enter, Tab or an arrow the next keys are for another cell. */
  const stillOn = (c: Commit) => c.byRule || (c.stays && !c.track.lost && c.sheet === o.sheetName() && isActive(c.cell));

  function reopenKept() {
    if (going) return;
    if (commits.some((c) => !c.started)) return;
    const gone = kept.filter((c) => c.file !== o.file?.());
    if (gone.length) {
      unseen.unshift(...gone);
      setKept(kept.filter((c) => c.file === o.file?.()));
    }
    sayUnseen();
    if (s.editing) return;
    const c = kept.find((k) => !k.waits && k.sheet === o.sheetName());
    if (c && !stillOn(c)) {
      c.waits = true;
      setKept(kept);
      return reopenKept();
    }
    if (c) putBack(c);
  }

  /** `asked`: the user went to the cell for it. */
  function putBack(c: Commit, asked = false): boolean {
    setKept(kept.filter((k) => k !== c));
    o.select?.(c.cell.row, c.cell.col);
    outsideThen = c.byRule ? c.outside : h.outsideChanges();
    // From here on the cell the user went to is followed.
    const lost = asked && !!c.track.lost;
    mine = { id: c.id, track: lost ? tracks.accepted(c.track) : c.track, back: c.value, lost, numbers: c.numbers };
    set({ origin: "cell", editing: { row: c.cell.row, col: c.cell.col, original: c.original, sheet: c.sheet, kept: true, byRule: c.byRule, ...marks(c.track), asked }, draft: c.value, mode: "edit" });
    return true;
  }

  function bringBack(text: KeptText): boolean {
    const c = keptOf(text);
    return !!c && !s.editing && !going && c.file === o.file?.() && c.sheet === o.sheetName() && putBack(c, true);
  }

  /** A text the file sent back, or whose file another writer changed since: only Enter writes it. */
  const needsEnter = () => !!s.editing?.kept && !(s.editing.byRule && mine && !touched(mine.track) && h.outsideChanges() === mine.track.outside);

  /** The user leaves such a text without Enter: written by itself it could replace another writer's. */
  function setAside(): boolean {
    tracks.settle();
    if (!needsEnter()) return false;
    const e = s.editing!;
    const sheet = e.sheet ?? o.sheetName()!;
    const value = input();
    dropCheck();
    set({ editing: null });
    if (mine?.lost) mine.track.lost = true;
    if (e.lost || sheet !== o.sheetName() || !sameTyped({ value, numbers: mine?.numbers }, inputAt(e.row, e.col))) {
      setKept([{ id: mine?.id ?? ++ids, conflicts: h.conflicts(), file: o.file?.(), sheet, cell: e, value, numbers: mine?.numbers, original: e.original, track: mine?.track ?? tracks.start(sheet, e), typed: true, stays: false, waits: true, grow: null, after: null, waited: false, verdict: null, started: true, refused: true, outside: outsideThen }, ...kept]);
    }
    reopenKept();
    return true;
  }

  // ─── The sheet is read again under a text ───

  const marks = (t: TextTrack) => ({ theirs: t.lost ? undefined : t.theirs, moved: t.shifted, lost: t.lost });
  const same = (text: Typed, t: TextTrack) => !t.lost && t.theirs !== undefined && sameTyped(text, t.theirs);

  function texts(): TrackedText[] {
    const list: TrackedText[] = [];
    for (const c of [...kept, ...commits]) {
      if (c.landed || c.dropped || c.file !== o.file?.()) continue;
      list.push({ track: c.track, sheet: c.sheet, row: c.cell.row, col: c.cell.col, move: (sheet, row, col) => ((c.sheet = sheet), (c.cell = { ...c.cell, sheet, row, col })) });
    }
    const e = s.editing;
    const m = mine;
    const sheet = m?.at?.sheet ?? e?.sheet ?? o.sheetName();
    if (e && m && sheet) list.push({ track: m.track, sheet, row: m.at?.row ?? e.row, col: m.at?.col ?? e.col, move: (sheet, row, col) => (m.at = { sheet, row, col }) });
    return list;
  }

  const tracks = createTextTracks({
    history: h,
    sheetName: o.sheetName,
    texts,
    ownText: (sheet, row, col) => (behind ? written.texts.get(placeOf(sheet, { row, col }))?.value : undefined),
    spillAnchor: o.spillAnchor,
    grounded: o.grounded,
    changed: followed,
  });

  const queued = createQueuedPreview({
    commits,
    preview: o.preview,
    here: (c) => c.file === o.file?.() && c.sheet === o.sheetName() && tracks.steady({ track: c.track, sheet: c.sheet, row: c.cell.row, col: c.cell.col }),
  });

  /** Some texts have another cell now, or another writer's value in it. */
  function followed() {
    // The file has it already.
    if (kept.length) setKept(kept.filter((c) => !same(c, c.track)));
    const e = s.editing;
    const m = mine;
    if (!e || !m) return;
    const { at, track, back } = m;
    m.at = undefined;
    const only = touched(track);
    const now = m.lost ? { theirs: undefined, moved: undefined, lost: true, asked: !track.lost } : { ...marks(track), asked: e.asked };
    // Nothing new about this cell: an Enter that waits for its check still counts.
    if (!at && now.theirs === e.theirs && !now.moved === !e.moved && !now.lost === !e.lost && now.asked === e.asked) return;
    // An Enter whose check is still running was given before this could be seen.
    if (only) dropCheck();
    if (back !== undefined && s.draft === back && same({ value: back, numbers: m.numbers }, track)) {
      set({ editing: null });
      return reopenKept();
    }
    set({ editing: { ...e, ...at, kept: back !== undefined || only, ...now } });
    if (at && at.sheet === o.sheetName()) o.select?.(at.row, at.col);
  }

  function sheetRead(old: CellSource | null, next: CellSource | null, version: string | undefined) {
    tracks.read(old, next, version);
    if (h.versionSure()) behind = h.layoutBehind();
    queued.follow(true);
  }

  // What was read during a write is judged by its answer, a move of this session once it is recorded.
  h.onChange(() => {
    tracks.settle();
    queued.follow();
  });

  /** The undo step of a written commit: reverts the write's revision, or writes the inputs back. */
  function stepOf(sheet: string, { cell, value, numbers }: Commit, res: NonNullable<Awaited<ReturnType<EditHistory["write"]>>>): EditStep {
    const cells = res.cells.map((c) => ({
      row: c.row,
      col: c.col,
      before: c.previous,
      after: c.value,
      ...(c.previousFormat ? { beforeFormat: c.previousFormat } : {}),
      ...(c.previousPlain ? { beforePlain: true } : {}),
      ...(numbers ? { numbers } : {}),
    }));
    // Undo reverts the edit's revision, so the file is exactly what it was: the format and
    // height a line break changed, a dynamic array the typed cell was part of, cached values the
    // evaluator cannot compute. Writing the previous input back is the fallback for a write
    // without a revision.
    let revision = res.revisionId;
    if (!revision) return { sheet, cells };
    const replay = async (side: "before" | "after") => {
      if (side === "before") {
        const id = revision!;
        const shown = sheet === o.sheetName() ? o.preview?.(cells.map((c) => ({ row: c.row, col: c.col, value: c.before, ...otherSigns(numbers) }))) : undefined;
        // One revert path: the history's transport names the file at undo time. A host that
        // shows another file clears the history first, so that is the file of the edit.
        const undone = !!(await h.revert(id, shown));
        if (undone) for (const c of cells) o.onEdited?.({ sheet, row: c.row, col: c.col, value: c.before });
        return undone;
      }
      const again = await h.write(sheet, [{ row: cell.row, col: cell.col, value, ...otherSigns(numbers) }]);
      if (again?.revisionId) revision = again.revisionId;
      if (again) for (const c of again.cells) o.onEdited?.({ sheet, row: c.row, col: c.col, value: c.value });
      return !!again;
    };
    return { sheet, cells, replay };
  }

  /** `left`: the focus went to something else, which has the next keys. */
  async function commit(move: EditMove = null, check = true, left = false) {
    tracks.settle();
    const e = s.editing;
    const sheet = e?.sheet ?? o.sheetName();
    if (!e || !sheet) return;
    const file = o.file?.();
    const draft = s.draft;
    const value = input();
    if (s.checking) return;
    if (needsEnter()) {
      if (e.lost && !e.asked) return void setAside();
      if (o.mayReplace?.() === false) return;
    }
    if (check && o.validate && value !== e.original) {
      let ok = o.validate(sheet, e.row, e.col, value);
      if (typeof ok === "object") {
        const mine = { cell: e, file, sheet, value, move, verdict: ok };
        pending = mine;
        set({ checking: true });
        try {
          ok = await ok;
        } catch (err) {
          // Given up, or left: then the queued commit has the failure.
          if (pending !== mine) return;
          o.notify?.("canvas_edit_failed", { error: editErrorOf(err).message });
          throw err;
        } finally {
          if (pending === mine) dropCheck();
        }
        if (s.editing !== e) return;
        // The text changed without a key that goes on (a menu, a tool): not checked yet.
        if (ok === true && s.draft !== draft) return commit(move);
        // Refused on another sheet than the one shown now: the text waits for its own.
        if (ok === false && sheet !== o.sheetName()) return close(e, file, sheet, value, null, true, Promise.resolve(false));
        // Another cell was selected meanwhile: the selection stays there.
        if (!isActive(e)) move = null;
      }
      if (s.editing !== e) return;
      // Cancelled: the editor closes without a write, as Excel's Cancel.
      if (ok === "cancel") return cancel();
      // Refused: the editor stays open on the typed text, as in Excel.
      if (!ok) return;
    }
    await close(e, file, sheet, value, move, check, null, left);
  }

  function isActive(c: { row: number; col: number }): boolean {
    const at = o.active();
    return at.row === c.row && at.col === c.col;
  }

  function leaveCheck(): boolean {
    const p = pending;
    if (!p || s.editing !== p.cell) return false;
    const value = input();
    // Changed since without a key that goes on (a menu, a tool): the check was not about this text.
    const verdict = value === p.value ? p.verdict : Promise.resolve(o.validate!(p.sheet, p.cell.row, p.cell.col, value));
    dropCheck();
    void close(p.cell, p.file, p.sheet, value, isActive(p.cell) ? p.move : null, true, verdict);
    return true;
  }

  function checkOf(sheet: string, row: number, col: number, value: string): "open" | "left" | "gone" {
    const same = (c: { sheet: string; cell: EditingCell; value: string }) => c.sheet === sheet && c.cell.row === row && c.cell.col === col && c.value === value;
    if (pending && same(pending)) return "open";
    return commits.some((c) => c.verdict && same(c)) ? "left" : "gone";
  }

  /** What the shown sheet's tables do after `value` is written in the cell. */
  function followUps(c: { row: number; col: number }, value: string) {
    const text = value.trim();
    return {
      // A value typed next to a table grows it (Excel's auto-expansion), its own undo step.
      expand: text ? (o.tableExpandAt?.(c.row, c.col) ?? null) : null,
      // A formula typed into a table column fills it (Excel's calculated column), its own undo step.
      fill: text.startsWith("=") ? (o.tableColumnFillAt?.(c.row, c.col) ?? null) : null,
    };
  }

  /** Closes the editor on `value`, moves the selection and writes in turn. */
  async function close(e: EditingCell, file: string | undefined, sheet: string, value: string, move: EditMove, check: boolean, verdict: Commit["verdict"], left = !!verdict) {
    // Of a text that only Enter writes the user has seen what was to be seen.
    const track = !mine ? tracks.start(sheet, e) : e.kept ? tracks.accepted(mine.track) : mine.track;
    set({ editing: null });
    o.focusGrid();
    const shown = sheet === o.sheetName() && file === o.file?.();
    // The file may have been read again since the text was typed.
    if (e.kept && shown) {
      const now = inputAt(e.row, e.col);
      e = { ...e, original: sameTyped({ value, numbers: mine?.numbers }, now) ? value : now };
    }
    // Tab on a table's last cell: the table gains a row after the write (Excel).
    const grow = move === "right" && shown ? (o.tableRowAtTab?.(e.row, e.col) ?? null) : null;
    if (move && shown && !grow) o.move(...STEPS[move]);
    if (value === e.original && !grow) return reopenKept();
    const waits = h.state().commits > 0 || h.state().saving;
    const c: Commit = { id: mine?.id ?? ++ids, conflicts: h.conflicts(), file, sheet, cell: e, value, numbers: mine?.numbers, original: e.original, track, typed: check, stays: !move && !left && shown && isActive(e), grow, after: shown && !waits ? followUps(e, value) : null, waited: waits, verdict, started: false, refused: false, outside: outsideThen };
    // Typed anew over a text its rule had refused: that one was never on its way.
    const bad = of(kept, c.cell, sheet).find((k) => k.byRule && !touched(k.track));
    if (bad) {
      c.original = bad.original;
      setKept(kept.filter((k) => k !== bad));
    }
    if (e === openedEarly && c.typed && h.conflicts() !== conflictsThen && !h.stopped()) {
      // Typed for the sheet as it was before a conflict: its cell may have moved, so it is kept
      // like the texts that were queued.
      o.notify?.("canvas_edit_conflict");
      c.waits = !stillOn(c);
      keep(c, true);
      return reopenKept();
    }
    commits.push(c);
    let turn: CommitTurn = "ran";
    try {
      const ran = h.queueCommit(() => run(c, shown));
      queued.follow();
      if (waits) void verdict?.then((ok) => ((c.allowed = ok === true), queued.follow())).catch(() => {});
      turn = await ran;
      // A conflict has had its notice.
      if (turn === "late") o.notify?.("canvas_edit_busy_notice");
    } finally {
      commits.splice(commits.indexOf(c), 1);
      tracks.settle();
      queued.follow();
      // The value the file has is no loss, unless another writer may have replaced it.
      if ((turn !== "ran" || c.refused) && c.typed && !c.dropped && (value !== c.original || touched(c.track) || h.conflicts() !== c.conflicts)) {
        c.waits = !stillOn(c) || (!c.byRule && !!s.editing);
        keep(c, turn !== "ran" || h.stopped());
      }
      reopenKept();
    }
  }

  /**
   * The answer to a check the user did not wait for. Only a yes writes; a no, a failure and no
   * answer within `IDLE_WAIT_MS` keep the text.
   */
  async function allowed(c: Commit, verdict: Promise<CellEditorVerdict>): Promise<boolean> {
    let ok: CellEditorVerdict = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const silence = new Promise<never>((_, reject) => (timer = setTimeout(() => reject(new Error("the check of the value did not answer")), IDLE_WAIT_MS)));
    try {
      ok = await Promise.race([verdict, silence]);
    } catch (e) {
      c.said = true;
      o.notify?.("canvas_edit_failed", { error: editErrorOf(e).message });
    } finally {
      clearTimeout(timer);
    }
    if (ok === true) return true;
    c.refused = true;
    c.byRule = true;
    c.dropped ||= ok === "cancel";
    return false;
  }

  /** Writes a commit and what follows it; true when that changed a table. */
  async function run(c: Commit, shown: boolean): Promise<CommitResult> {
    c.started = true;
    const here = () => c.file === o.file?.();
    if (c.verdict && !(await h.asking(allowed(c, c.verdict)))) return "refused";
    tracks.settle();
    const { sheet, cell, value } = c;
    if (touched(c.track) || tracks.open(c.track)) {
      // Its cell was changed while it waited for its turn: the user has not seen that.
      c.refused = true;
      if (same(c, c.track)) c.dropped = true;
      else o.notify?.("canvas_edit_conflict");
      return "refused";
    }
    if (!here() || c.dropped || (going && h.outsideChanges() !== c.outside)) {
      c.refused = true;
      return "refused";
    }
    const { grow } = c;
    if (value === cell.original) {
      return (await grow?.()) === false ? "refused" : true;
    }
    const base = h.baseVersion();
    const fresh = !h.layoutBehind() || written.version !== base;
    const res = await staying(() => h.write(sheet, [{ row: cell.row, col: cell.col, value, ...otherSigns(c.numbers) }], queued.send(c)));
    if (!res) {
      c.refused = true;
      return "refused";
    }
    c.landed = true;
    // It takes the place of what waited for this cell before it was typed.
    const before = c.track.lost ? [] : of(kept, cell, sheet).filter((k) => k.id < c.id && tracks.sure(k.track, k.sheet));
    if (before.length) setKept(kept.filter((k) => !before.includes(k)));
    // Another file is shown since: its history and tables are not this commit's.
    if (!here()) return false;
    written = { version: res.fileVersion, texts: fresh ? new Map() : written.texts };
    written.texts.set(placeOf(sheet, cell), { value, numbers: c.numbers });
    behind = h.layoutBehind();
    h.record(stepOf(sheet, c, res));
    for (const e of res.cells) o.onEdited?.({ sheet, row: e.row, col: e.col, value: e.value });
    const after = shown && sheet === o.sheetName() ? followUps(cell, value) : c.after;
    const expand = after?.expand ?? null;
    if (expand) await staying(expand);
    const calc = expand ? null : (after?.fill ?? null);
    if (calc) await staying(calc);
    if (grow) await grow();
    if (here()) written.version = h.baseVersion();
    behind = h.layoutBehind();
    return !!(expand || calc || grow);
  }

  // ─── The grid goes away ───

  function owed(): OwedCellText[] {
    type Owed = { id: number; track?: TextTrack } & OwedCellText;
    const plain = ({ sheet, row, col, value, numbers }: OwedCellText): OwedCellText => ({ sheet, row, col, value, ...(numbers ? { numbers } : {}) });
    const texts: Owed[] = commits.filter((c) => c.typed && !c.landed && !c.dropped && c.value !== c.original).map((c) => ({ id: c.id, track: c.track, sheet: c.sheet, row: c.cell.row, col: c.cell.col, value: c.value, numbers: c.numbers }));
    const e = s.editing;
    const sheet = e?.sheet ?? o.sheetName();
    if (e && sheet && (e.kept || s.draft !== e.original)) texts.push({ id: mine?.id ?? ids + 1, track: mine?.track, sheet, row: e.row, col: e.col, value: input(), numbers: mine?.numbers });
    // Of the texts on their way to a cell the newest counts. One that waits is none of them.
    const last = texts.filter((t) => t.track?.lost || !texts.some((n) => n.id > t.id && !n.track?.lost && n.sheet === t.sheet && n.row === t.row && n.col === t.col));
    return [...kept.map((c) => plain({ sheet: c.sheet, row: c.cell.row, col: c.cell.col, value: c.value, numbers: c.numbers })), ...last.map(plain)];
  }

  function forget() {
    for (const c of commits) c.dropped = true;
    queued.follow();
    unseen = [];
    setKept([]);
    if (s.editing && (s.editing.kept || s.draft !== s.editing.original)) {
      dropCheck();
      set({ editing: null });
    }
  }

  /** Runs a write of a commit during which the next cell may be typed. */
  async function staying<T>(write: () => T): Promise<Awaited<T>> {
    cellsStay = !h.state().saving;
    try {
      return await write();
    } finally {
      cellsStay = false;
    }
  }

  /** Clears the active cell (Delete): no validation, as in Excel. */
  async function clearActive() {
    if (!open("")) return;
    await commit(null, false);
  }

  function handleGridKey(e: K): boolean {
    if (!o.editable() || s.editing) return false;
    const mod = e.ctrlKey || e.metaKey;
    const k = e.key.toLowerCase();
    if (mod && k === "z") {
      void (e.shiftKey ? h.redo() : h.undo());
      return true;
    }
    if (mod && k === "y") {
      void h.redo();
      return true;
    }
    if (mod || e.altKey) return false;
    if (e.key === "F2" || (e.key === "Enter" && !e.shiftKey)) return open();
    if (e.key === "Delete") {
      void clearActive();
      return true;
    }
    if (e.key === "Backspace") return open("");
    if (e.key.length === 1 && !e.isComposing) return open(e.key);
    return false;
  }

  function handleEditorKey(e: K) {
    if (s.checking && e.key !== "Escape") {
      // From the formula bar. The grid's field leaves the check before the key gets here.
      if (goesOn(e)) leaveCheck();
      else if (e.key === "Enter" || e.key === "Tab") e.preventDefault();
      return;
    }
    if (e.isComposing || e.keyCode === 229) return;
    if (o.editorKey?.(e)) return;
    const arrow = ARROWS[e.key];
    // A key held down since the text before does not answer for this one.
    if (e.repeat && needsEnter() && (e.key === "Enter" || e.key === "Tab" || (arrow && s.mode === "enter"))) return e.preventDefault();
    const plain = !e.metaKey && !e.ctrlKey && !e.altKey;
    if (arrow && plain && s.mode === "enter") {
      e.preventDefault();
      void commit(arrow);
      return;
    }
    if (CARET_KEYS.has(e.key) && plain) {
      const el = textField(e.target);
      if (!el) return;
      const start = el.selectionStart!;
      const act = caretAction({
        key: e.key,
        shift: !!e.shiftKey,
        value: el.value,
        start,
        end: el.selectionEnd ?? start,
        direction: el.selectionDirection ?? "none",
        multiline: o.multiline?.() ?? el.value.includes("\n"),
      });
      if (act.kind === "handled") {
        e.preventDefault();
        if (act.select) el.setSelectionRange(act.select.start, act.select.end, act.select.direction);
      }
      return;
    }
    if (e.key === "F2") {
      e.preventDefault();
      set({ mode: s.mode === "edit" ? "enter" : "edit" });
      return;
    }
    if (e.key === "Enter" && (e.altKey || (e.ctrlKey && !e.metaKey))) {
      e.preventDefault();
      const el = textField(e.target);
      if (el) {
        // The caret stays after the break (the value is not re-rendered over it).
        el.setRangeText("\n", el.selectionStart!, el.selectionEnd ?? el.selectionStart!, "end");
        set({ draft: el.value });
      } else set({ draft: s.draft + "\n" });
      return;
    }
    if (e.key === "Enter") {
      e.preventDefault();
      void commit(e.shiftKey ? "up" : "down");
    } else if (e.key === "Tab") {
      e.preventDefault();
      void commit(e.shiftKey ? "left" : "right");
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation?.();
      cancel();
    }
  }

  function onEditorBlur(e?: { relatedTarget?: unknown }) {
    const to = e?.relatedTarget as { closest?: (selector: string) => unknown } | null | undefined;
    if (to && typeof to.closest === "function" && to.closest(`[${EDIT_SESSION_ATTR}]`)) return;
    // A text that came back is written when the owner says so, not when the window loses the focus.
    if (s.editing?.kept && (!to || s.checking || setAside())) return;
    if (s.editing) void commit(null, true, !!to);
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    setDraft,
    typedOver() {},
    input,
    writes: (text) => sameTyped({ value: input(), numbers: mine?.numbers }, text),
    setMode: (mode) => set({ mode }),
    setEditing(editing) {
      if (editing !== s.editing) dropCheck();
      if (editing !== s.editing) mine = editing && { track: tracks.start(editing.sheet ?? o.sheetName() ?? "", editing), numbers: signs() };
      set({ editing });
    },
    open,
    onEditorPointer,
    cancel,
    commit: (move?: EditMove) => commit(move),
    handleGridKey,
    handleEditorKey,
    onEditorBlur,
    leaveCheck,
    checkOf,
    sheetRead,
    reopenKept,
    bringBack,
    discard(text) {
      if (keptOf(text)) setKept(kept.filter((k) => k.id !== text.id));
    },
    setAside,
    dropKept: (sheet) => setKept(kept.filter((c) => c.sheet !== sheet)),
    leave: (on) => void (going = on),
    leaving: () => going,
    owed,
    forget,
  };
}
