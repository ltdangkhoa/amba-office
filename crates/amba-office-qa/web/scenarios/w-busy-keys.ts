/**
 * Keys pressed right after a click while another writer holds the file's lock: all of them are
 * carried out in their order, or none is and the text is kept in the bar. Never a letter without
 * the Backspace or Enter before it. A Telex keyboard changes a word by Backspaces and new letters,
 * so one dropped Backspace writes a wrong word.
 *
 * Every case has a file of its own: whether a paragraph may be typed in is asked once per version
 * of a file, and here it has to be asked while the lock is held. Without a lock the same keys are
 * the control. Judged is the text in the file on the disk, never the page.
 *
 * A case with a lock counts only when the lock was held from before the click until after the last
 * key, and a command of the viewer was answered `busy`. Else it fails as NOT MEASURED. Without a
 * lock nothing may be answered `busy`, and a lock seen after the last key has to be the viewer's own:
 * one of its commands that take it is running then (an Enter and a join are written at once).
 *
 * The cases on a table (`bk-cells-…`) hold the lock for 40 s or 10 s. In `bk-cells-changed` another
 * program writes between two locks; its write claims the file for a moment, as an agent does.
 *
 * `telex-new` proves nothing about the fault: its first key is a letter, and it was green before the
 * repair as well. It only guards what worked.
 */
import { byTestId, click, sleep, waitFor } from "../dom";
import { closeAll, officeVerify, openFromTree, projectWith } from "../files";
import type { Harness, StepContext } from "../harness";
import { cellsOffered, cellsSavedEarly, cellsTakenBack, cellsWritten, type CellHolder } from "../heldCells";
import type { QaDocument, QaFixture } from "../host";
import type { Scenario } from "../scenario";
import { bodyParas, documentXml, paraIndex, placePoint, wordIdle, wordReady, wordView } from "../word";
import { fireChar, fireKey } from "../wordFeel";
import { settled } from "../wordHunt";

export interface BusyKeysApp {
  /** Another writer takes the file's lock for `ms`; resolves once it is held. */
  lock(abs: string, ms: number): Promise<unknown>;
  /** Whether the file's lock is held right now. */
  locked(abs: string): Promise<boolean>;
  /** The page is not told that the file is taken: only the answers of its commands say so. */
  untold?: true;
  /** Another program's write to a document: engine ops. */
  write(f: QaDocument, abs: string, ops: unknown[]): Promise<unknown>;
}

/** The paragraphs of the fixture (`busy-keys-docx`). */
const HEAD = "Trang";
const TAIL = " 1 đoạn 1: doanh thu tăng.";
const P1 = HEAD + TAIL;
const P2 = "Trang 1 đoạn 2: chi phí giảm.";
const LAST = "Đoạn cuối.";

/** Between two strokes. The viewer hears `busy` 250 ms after the click: every key is pressed before that. */
const STROKE_MS = 20;
const KEYS_WITHIN_MS = 240;
/** Longer than a view stays read-only after `busy` (4 s), and the write behind it. */
const WRITTEN_MS = 20_000;
/** A wrong text that stays this long is what the file keeps. */
const STAYS_MS = 8000;

/** One stroke: Enter, or `back` Backspaces and `text`, sent at once as an input method does. */
type Stroke = "Enter" | { back?: number; text?: string };

interface Case {
  id: string;
  name: string;
  /** Where is clicked: the paragraph's text and the place in it, code points. */
  at: [start: string, offset: number];
  keys: Stroke[];
  /** The file's paragraphs afterwards. */
  file: string[];
  /** What stands in the bar when none of it was written: the paragraph with all the keys in it. Of
   * a join it is the paragraph the letters were typed in, for the file still has both. */
  offer: string;
}

const letters = (s: string): Stroke[] => Array.from(s).map((text) => ({ text }));
const CASES: Case[] = [
  { id: "telex-word", name: "Telex, the word that stands there: Trang, f", at: [P1, 5], keys: [{ back: 3, text: "àng" }], file: [`Tràng${TAIL}`, P2, LAST], offer: `Tràng${TAIL}` },
  { id: "telex-new", name: "Telex, a new word: vieejt", at: [P1, 5], keys: [...letters(" vie"), { back: 1, text: "ê" }, { back: 1, text: "ệ" }, ...letters("t")], file: [`Trang việt${TAIL}`, P2, LAST], offer: `Trang việt${TAIL}` },
  { id: "back", name: "Backspace by hand, then a letter", at: [P1, 5], keys: [{ back: 1 }, { text: "Q" }], file: [`TranQ${TAIL}`, P2, LAST], offer: `TranQ${TAIL}` },
  { id: "enter", name: "Enter by hand, then a letter", at: [P1, 5], keys: ["Enter", { text: "Q" }], file: [HEAD, `Q${TAIL}`, P2, LAST], offer: `${HEAD}\nQ${TAIL}` },
  { id: "join", name: "Backspace that joins two paragraphs, then letters", at: [P2, 0], keys: [{ back: 1 }, ...letters("ab")], file: [`${P1}ab${P2}`, LAST], offer: `ab${P2}` },
];
/** How long the lock is held, and the time of the strokes on top; 0 is the control. */
const LOCKS = [0, 400, 1500];

const nfc = (s: string | null | undefined) => (s ?? "").normalize("NFC");
const show = (paras: string[]) => paras.map((t) => t || "∅").join(" | ");
const same = (a: string[], b: string[]) => a.length === b.length && a.every((t, i) => t === nfc(b[i]));
const fileOf = (c: Case, ms: number) => `desk/${c.id} khoa ${ms}.docx`;
const textOf = async (abs: string) => bodyParas(await documentXml(abs)).map((p) => p.text);
const kept = () => (byTestId("word-held", wordView().el) ? nfc(byTestId("word-held-text", wordView().el)?.textContent) : null);

// ─── The answers `busy` ───

const busy: Array<{ cmd: string; at: number }> = [];
/** The viewer's commands on the document that run right now. */
const running: string[] = [];
/** Those that only read and never take the file's lock (`check_paragraph` does take it). */
const READS = /^(?:docx_(?:page|page_layout|page_layout_update|page_setup_read|run_format|hit|layout|step)|studio_word_(?:page|layout|layout_update|page_setup|format|hit|step|typed_lines))$/;
let watching = false;

/** Notes every command on the document while it runs, and those answered `busy`. The IPC transport is wrapped, as `traceIpc` does. */
function watchBusy() {
  if (watching) return;
  watching = true;
  const orig = window.fetch.bind(window);
  window.fetch = async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    const cmd = /^(?:ipc:\/\/localhost|https?:\/\/ipc\.localhost)\/((?:docx|studio_word)_[^/?#]+)/.exec(url)?.[1];
    if (cmd) running.push(cmd);
    const res = await orig(input, init).finally(() => cmd && running.splice(running.indexOf(cmd), 1));
    if (cmd && (res.headers.get("content-type") ?? "").includes("json")) {
      const at = performance.now();
      void res.clone().text().then((t) => {
        if (t.length < 2000 && /"kind"\s*:\s*"busy"/.test(t)) busy.push({ cmd, at });
      }, () => {});
    }
    return res;
  };
}

// ─── The keys ───

function stroke(k: Stroke) {
  if (k === "Enter") return void fireKey("Enter");
  for (let i = 0; i < (k.back ?? 0); i++) fireKey("Backspace");
  for (const ch of Array.from(k.text ?? "")) fireChar(ch);
}

/** Clicks at the place of `c` and presses its keys at once. The lock is taken right before the click. */
async function press(app: BusyKeysApp, c: Case, abs: string, ms: number) {
  await sleep(550); // Apart from any click before: two in a row are a double click.
  const p = await placePoint(paraIndex(c.at[0]), c.at[1]);
  const page = wordView().el.querySelector<HTMLElement>(`.wpv-page[data-page="${p.page}"]`)!;
  const init = { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 0, buttons: 1, pointerId: 1, pointerType: "mouse", isPrimary: true };
  if (ms) await app.lock(abs, ms);
  const held = performance.now();
  page.dispatchEvent(new PointerEvent("pointerdown", init));
  window.dispatchEvent(new PointerEvent("pointerup", { ...init, buttons: 0 }));
  for (const [i, k] of c.keys.entries()) {
    if (i) await sleep(STROKE_MS);
    stroke(k);
  }
  const took = performance.now() - held;
  const own = [...running];
  const still = await app.locked(abs);
  return { held, took, still, own };
}

/** Waits for what becomes of the keys: the text in the file, or kept in the bar, or a wrong one that stays. */
async function become(c: Case, abs: string, before: string[]) {
  let last = show(before);
  let since = performance.now();
  await waitFor(async () => {
    const now = await textOf(abs);
    if (show(now) !== last) [last, since] = [show(now), performance.now()];
    return same(now, c.file) || kept() !== null || (!same(now, before) && performance.now() - since > STAYS_MS);
  }, "the text in the file", WRITTEN_MS).catch(() => null);
  await settled();
  await sleep(1000);
  return { now: await textOf(abs), bar: kept() };
}

async function judge(s: StepContext, app: BusyKeysApp, c: Case, abs: string, ms: number) {
  const before = await textOf(abs);
  s.must(same(before, [P1, P2, LAST]), `the file before: ${show(before)}`);
  // An app that asks only with its write asks after the last key.
  const { held, took, still, own } = await press(app, c, abs, ms && ms + (c.keys.length - 1) * STROKE_MS);
  const { now, bar } = await become(c, abs, before);

  const answers = busy.filter((b) => b.at >= held);
  const first = answers[0];
  const what = `${took.toFixed(0)} ms from the lock to the last key; lock ${still ? "held" : "free"} then${ms ? "" : `, the viewer runs ${own.join(", ") || "nothing"}`}; ${answers.length} answers "busy"${first ? ` (${first.cmd} after ${(first.at - held).toFixed(0)} ms)` : ""}`;
  if (ms) {
    const sure = still && took < Math.min(ms, KEYS_WITHIN_MS) && !!first;
    s.check(sure, `${sure ? "" : "NOT MEASURED: "}the lock was held while the keys came: ${what}`);
  } else s.check(!first && (!still || own.some((cmd) => !READS.test(cmd))), `nobody else has the file: ${what}`);

  const written = same(now, c.file) && bar === null;
  const none = same(now, before) && bar === nfc(c.offer);
  const got = `the file: ${show(now)}; the bar: ${bar === null ? "none" : JSON.stringify(bar)}${bar !== null && !none ? `, expected ${JSON.stringify(c.offer)}` : ""}`;
  // Without a lock there is no reason to keep anything back.
  s.check(written || (ms > 0 && none), `${ms ? "exactly what was typed, or nothing of it and the text in the bar" : "exactly what was typed"}: expected ${show(c.file)}; ${got}`);
  s.note(`${what}; ${written ? "written" : none ? "kept in the bar" : got}`);
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the Office verifier passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

// ─── The cells of a table ───

/** The longest lock there is (`qa_lock_file`), and how long before the end of one the next is asked for: it waits 2 s at most. */
const LOCK_MS = 40_000;
const AHEAD_MS = 1000;

/** The lock, held for `ms`: in one piece, or a first one of `first` and the rest right behind it. */
class Locks implements CellHolder {
  private from = 0;
  private chain: Promise<unknown> = Promise.resolve();
  private failed = "";
  readonly untold?: true;
  constructor(private s: StepContext, private app: BusyKeysApp, private f: QaDocument, private abs: string, private ms: number, private first = LOCK_MS) {
    this.untold = app.untold;
  }
  async begin() {
    const first = Math.min(this.ms, this.first, LOCK_MS);
    await this.app.lock(this.abs, first);
    this.from = performance.now();
    this.chain = this.goOn(this.from + first).catch((e) => (this.failed = String(e)));
  }
  private async goOn(until: number) {
    const end = this.from + this.ms;
    while (until < end - AHEAD_MS) {
      await sleep(until - AHEAD_MS - performance.now());
      const next = Math.min(LOCK_MS, Math.round(end - until));
      await this.app.lock(this.abs, next);
      until = performance.now() + next;
    }
  }
  async held(at: string) {
    const ok = !this.failed && (await this.app.locked(this.abs));
    this.s.check(ok, `${ok ? "" : "NOT MEASURED: "}the lock is held ${at}${this.failed && `: ${this.failed}`}`);
  }
  async end() {
    await this.chain;
    await waitFor(async () => !(await this.app.locked(this.abs)), "the lock to go", this.ms + 2000).catch(() => null);
  }
  /** Asked for before the next lock, it goes in between the two. */
  change = (row: number, col: number, text: string) => this.app.write(this.f, this.abs, [{ op: "set_cell", table: 1, row: row + 1, col: col + 1, text }]);
}

const CELL_KEYS = `"12", Tab, "34", ↓, "56" in a table, a key every 250 ms.`;
/** `untold`: only for an app whose page is not told. */
const CELLS: Array<{ id: string; short: string; text: string; ms: number; first?: number; untold?: true; run(s: StepContext, abs: string, locks: Locks): Promise<void> }> = [
  { id: "bk-cells-10000", short: "Three cells are filled (locked 10 s)", text: `${CELL_KEYS} Then each text comes into its own cell by itself.`, ms: 10_000, run: (s, abs, l) => cellsWritten(s, abs, l, 10_000) },
  { id: "bk-cells-40000", short: "Three cells are filled (locked 40 s)", text: `${CELL_KEYS} The second and the third cell are empty. The offer has one line per cell; copied, a tab stands between the cells of a row and a line break between rows. Save puts each text into its own cell, and one ⌘Z takes all three back.`, ms: 40_000, run: (s, abs, l) => cellsOffered(s, abs, l, 40_000, "empty") },
  { id: "bk-cells-text", short: "Three cells are filled (locked 40 s), the last one has a text", text: `${CELL_KEYS} Copy gives all three texts; Save is off, the bar says why, and nothing is written.`, ms: 40_000, run: (s, abs, l) => cellsOffered(s, abs, l, 40_000, "text") },
  { id: "bk-cells-changed", short: "Three cells are filled (locked 40 s), another program writes one of them", text: `${CELL_KEYS} Nothing is written, Save is off, and Copy gives all three texts.`, ms: 40_000, first: 5000, run: (s, abs, l) => cellsOffered(s, abs, l, 40_000, "changed") },
  { id: "bk-cells-undo", short: "A letter, Tab, ⌘Z and a letter in a table (locked 40 s)", text: `"Z", Tab, ⌘Z, "W" at the end of the first cell. Only the first cell with "W" is offered. Save writes it, and the second cell keeps its text.`, ms: 40_000, run: (s, abs, l) => cellsTakenBack(s, abs, l, 40_000, true) },
  { id: "bk-cells-early", short: "Three cells are filled (locked 50 s), Save is pressed too early", text: `${CELL_KEYS} The texts are offered, and Save is pressed while the file is still locked. Nothing is written then; afterwards all three are in their cells, or all three are still offered.`, ms: 50_000, untold: true, run: (s, abs, l) => cellsSavedEarly(s, abs, l, 50_000) },
];

export const wordBusyKeys = (app: BusyKeysApp): Scenario => ({
  ref: "w-busy-keys",
  title: "Keys pressed right after a click while the file is locked: all of them, or none",
  async run(h: Harness) {
    h.stepDeadlineMs = 90_000;
    watchBusy();
    const cells = CELLS.filter((c) => !c.untold || app.untold);
    const steps = LOCKS.flatMap((ms) => CASES.map((c) => ({ id: `bk-${c.id}-${ms}`, ms, c })));
    const p = await projectWith(h, "Word busy keys QA", [
      ...steps.map(({ id, ms, c }): QaFixture => ["busy-keys-docx", fileOf(c, ms), [id]]),
      ...cells.map(({ id }): QaFixture => ["table-docx", `desk/${id}.docx`, [id]]),
    ]);
    for (const { id, ms, c } of steps) {
      const how = ms ? `Another writer holds the file's lock for ${ms} ms` : "Nobody else has the file";
      await h.step(id, `${c.name} (${ms ? `locked ${ms} ms` : "no lock"})`, `${how}. The place is clicked and the keys follow at once. The file has exactly what was typed${ms ? ", or nothing of it and the text is kept in the bar" : ""}.`, async (s) => {
        await closeAll();
        await openFromTree(fileOf(c, ms));
        await wordReady();
        await waitFor(() => !wordView().layout.value?.partial, "the whole document laid out", 20_000);
        await wordIdle();
        await judge(s, app, c, p.abs(fileOf(c, ms)), ms);
      });
    }
    h.stepDeadlineMs = 180_000;
    for (const { id, short, text, ms, first, run } of cells) {
      const rel = `desk/${id}.docx`;
      await h.step(id, short, text, async (s) => {
        await closeAll();
        await openFromTree(rel);
        await wordReady();
        await wordIdle();
        const locks = new Locks(s, app, { projectId: p.project.id, path: rel }, p.abs(rel), ms, first);
        try {
          await run(s, p.abs(rel), locks);
        } finally {
          await locks.end();
        }
        const v = await officeVerify(p.abs(rel));
        s.check(!v.problems.length, `the Office verifier passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
        await s.shot("end");
        // An app may keep a document open while a text of it is offered.
        const drop = byTestId("word-held-discard", wordView().el);
        if (drop) click(drop);
      });
    }
  },
});
