/**
 * Keys pressed in a document while an agent's run has claimed the file (`qa_hold_file`, the claim a
 * running agent takes): every key is taken and waits, one line says so, and the text is written once
 * the run is over. When the run lasts longer than anyone waits, the text is offered and no more keys
 * are taken until the file is free. A text the run wrote is never replaced unasked. A format
 * waits like a letter, and the letters behind it get it.
 *
 * Every case has a file of its own. Judged is the file on the disk; of the page only test ids and
 * their state are read, never its words. A case counts only when the page knew of the claim while
 * the keys came; else it fails as NOT MEASURED. A claim ends 3 s after the run (its grace), so the
 * file is busy that much longer than the run lasts.
 *
 * The cases without a run (`ak-free`, `ak-cells-free`, `ak-list-back-free`, `ak-list-enter-free`) are controls: they
 * say that the keys and the judge are right, and prove nothing about a run.
 */
import { byTestId, click, sleep, waitFor } from "../dom";
import { closeAll, closeFile, officeVerify, openFromTree, projectWith } from "../files";
import type { Harness, StepContext } from "../harness";
import { cellsOffered, cellsTakenBack, cellsWritten, type CellHolder } from "../heldCells";
import { host, type QaDocument, type QaFixture, type QaPlace } from "../host";
import type { Scenario } from "../scenario";
import { bodyParas, clickText, documentXml, paraIndex, placePoint, wordIdle, wordReady, wordView, type BodyPara } from "../word";
import { fireChar, fireKey } from "../wordFeel";
import { caretPt, settled } from "../wordHunt";

export interface AgentRunKeysApp {
  /** The agent's own write to a document: engine ops, blocks counted from 1. */
  write(f: QaDocument, abs: string, ops: unknown[]): Promise<unknown>;
  /** What the app says now about texts that closed files did not get, each with its text. */
  keptNotices(): string[];
}

const DESK = (id: string) => `desk/${id}.docx`;
const KEY_MS = 100;
const RUN_MS = 5000;
const LONG_MS = 40_000;
/** The text waits 30 s for the file, from the first write that found it busy. */
const WAITS_MS: [number, number] = [25_000, 36_000];
/** After the claim: the write behind it, and a wrong one that would follow. */
const WRITTEN_MS = 15_000;
const QUIET_MS = 2500;
/** Letters behind a refused key are refused with it until a pause of 2 s. */
const PAUSED_MS = 2500;
/** Typed on for so long behind a refused key. */
const TYPED_ON_MS = 10_000;

/** The paragraphs of `busy-keys-docx`. */
const TAIL = " 1 đoạn 1: doanh thu tăng.";
const P1 = `Trang${TAIL}`;
const REST = ["Trang 1 đoạn 2: chi phí giảm.", "Đoạn cuối."];
const FILE = [P1, ...REST];

/** One stroke: a key, or `back` Backspaces and `text`, sent at once as an input method does. */
type Stroke = "Enter" | "Backspace" | { back?: number; text: string };
const letters = (s: string): Stroke[] => Array.from(s).map((text) => ({ text }));
/** Telex " vieejt nam". */
const WORD: Stroke[] = [...letters(" vie"), { back: 1, text: "ê" }, { back: 1, text: "ệ" }, ...letters("t nam")];
const LINES: Stroke[] = [...WORD, "Enter", ...letters("moi")];
const TYPED = ["Trang việt nam", `moi${TAIL}`, ...REST];

const nfc = (s: string | null | undefined) => (s ?? "").normalize("NFC");
const show = (paras: string[]) => paras.map((t) => t || "∅").join(" | ");
const same = (a: string[], b: string[]) => a.length === b.length && a.every((t, i) => t === nfc(b[i]));

// ─── The page ───

const el = (id: string) => byTestId(id, wordView().el);
const line = () => el("word-agent-wait")?.dataset.state ?? null;
const bar = () => el("word-held");
const kept = () => (bar() ? nfc(el("word-held-text")?.textContent) : null);
const claimed = () => (wordView().editor as unknown as { fileBusy: { busy: { value: boolean } } }).fileBusy.busy.value;

/** A notice that came up: when, for how long, and whether the page was painted with it. */
interface Notice {
  text: string;
  warn: boolean;
  /** It came while the file was claimed. */
  claimed: boolean;
  at: number;
  ms: number;
  /** Frames drawn while it stood there; at 0 nobody has seen it. */
  frames: number;
}
/** What the page showed since `watch`. */
interface Seen {
  /** Times the bar with a text that is not saved came up, and those while the file was claimed. */
  offers: number;
  early: number;
  /** Also a notice that took the place of another. */
  notices: Notice[];
  stop(): void;
}
function watch(): Seen {
  const t0 = performance.now();
  const seen: Seen = { offers: 0, early: 0, notices: [], stop: () => (look(), mo.disconnect(), (on = false)) };
  const said = () => (el("word-edit-notice")?.textContent ?? "").trim();
  let [hadBar, had, on] = [!!bar(), said(), true];
  let now: Notice | null = null;
  const look = () => {
    const [b, n] = [!!bar(), said()];
    if (b && !hadBar) {
      seen.offers++;
      if (claimed()) seen.early++;
    }
    if (now) now.ms = performance.now() - t0 - now.at;
    if (n !== had) {
      now = n ? { text: n, warn: el("word-edit-notice")!.classList.contains("warn"), claimed: claimed(), at: performance.now() - t0, ms: 0, frames: 0 } : null;
      if (now) seen.notices.push(now);
    }
    [hadBar, had] = [b, n];
  };
  const mo = new MutationObserver(look);
  mo.observe(wordView().el, { childList: true, subtree: true, characterData: true });
  // A frame after the one it came in: the page was painted with it in between.
  const frame = () => {
    const was = now;
    if (on) requestAnimationFrame(() => (was && was === now && was.frames++, frame()));
  };
  frame();
  return seen;
}
const shown = (seen: Seen) => seen.notices.filter((n) => n.frames > 0);
const told = (ns: Notice[]) => ns.map((n) => `"${n.text}" ${n.claimed ? "during" : "outside"} the run, at ${n.at.toFixed(0)} ms for ${n.ms.toFixed(0)} ms, ${n.frames} frames`).join(" / ") || "none";

/** Presses `keys` at a person's pace; `after` runs behind each. */
async function press(keys: Stroke[], after?: (i: number) => void | Promise<void>) {
  for (const [i, k] of keys.entries()) {
    if (typeof k === "string") fireKey(k);
    else {
      for (let n = 0; n < (k.back ?? 0); n++) fireKey("Backspace");
      for (const ch of Array.from(k.text)) fireChar(ch);
    }
    await sleep(KEY_MS);
    await after?.(i);
  }
}

/** Watches the line from now on: how often it did not say `state` while the file was claimed. */
function lineStays(state: string) {
  let [looks, wrong] = [0, 0];
  const t = setInterval(() => {
    if (!claimed()) return;
    looks++;
    if (line() !== state) wrong++;
  }, 50);
  return { stop: () => (clearInterval(t), { looks, wrong }) };
}

// ─── A run ───

/** An agent's run on the open file, from its claim to its end. */
class Run {
  private from = 0;
  constructor(private f: QaDocument) {}
  async begin() {
    this.from = performance.now();
    await host().hold(this.f, true);
    await waitFor(claimed, "the page to know of the run", 5000);
  }
  /** Ends the run `ms` after its begin and waits until the file is free. */
  async end(ms: number) {
    await sleep(Math.max(0, this.from + ms - performance.now()));
    await host().hold(this.f, false);
    await this.free();
  }
  free = () => waitFor(() => !claimed(), "the claim to end", 10_000);
  /** Whatever became of the step, the next one finds no claim. */
  release = () => host().hold(this.f, false).catch(() => {});
}

interface Doc {
  f: QaDocument;
  abs: string;
  run: Run;
}
const paras = async (d: Doc) => bodyParas(await documentXml(d.abs));
const texts = async (d: Doc) => (await paras(d)).map((p) => p.text);

/** Waits until the file has `want` or the time is over, then long enough for a wrong write behind it. */
async function becomes(d: Doc, want: string[]) {
  await waitFor(async () => same(await texts(d), want), "the text in the file", WRITTEN_MS).catch(() => null);
  await settled();
  await sleep(QUIET_MS);
  return texts(d);
}

async function verify(s: StepContext, d: Doc) {
  const v = await officeVerify(d.abs);
  s.check(!v.problems.length, `the Office verifier passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

const known = (s: StepContext, at: string) => s.check(claimed(), `${claimed() ? "" : "NOT MEASURED: "}the page knows of the run ${at}`);
const fileIs = (s: StepContext, got: string[], want: string[], what: string) => s.check(same(got, want), `${what}: expected ${show(want)}; the file: ${show(got)}`);

// ─── The cases ───

interface Case {
  id: string;
  short: string;
  text: string;
  fixture: string;
  body(s: StepContext, d: Doc, app: AgentRunKeysApp): Promise<void>;
}

/** The paragraphs of `headings-docx` around the user's, and what the agent makes of them. */
const HEAD = "Giới thiệu";
const nth = (i: number) => `${HEAD}: đoạn ${i} của mục này, nội dung giả lập để có nhiều trang.`;
const AGENT = ["Agent viết lại đoạn một.", "Agent thêm đoạn hai.", "Agent thêm đoạn ba."];
const AT = Array.from(`${HEAD}: đoạn 2`).length;

/** The run as `heldCells` drives it; the agent writes the cell. */
const holder = (s: StepContext, d: Doc, app: AgentRunKeysApp): CellHolder => ({
  begin: () => d.run.begin(),
  held: (at) => void known(s, at),
  end: (ms) => d.run.end(ms),
  change: (row, col, text) => app.write(d.f, d.abs, [{ op: "set_cell", table: 1, row: row + 1, col: col + 1, text }]),
});
const CELL_KEYS = `"12", Tab, "34", ↓, "56" in a table, a key every 250 ms.`;
const CELLS: Case[] = [
  {
    id: "ak-cells-free",
    short: "Three cells are filled, no run",
    text: `${CELL_KEYS} Each text comes into its own cell.`,
    fixture: "table-docx",
    body: (s, d) => cellsWritten(s, d.abs, null),
  },
  {
    id: "ak-cells-10",
    short: "Three cells are filled during a run of 10 s",
    text: `${CELL_KEYS} After the run each text comes into its own cell by itself; nothing is offered.`,
    fixture: "table-docx",
    body: (s, d, app) => cellsWritten(s, d.abs, holder(s, d, app), 10_000),
  },
  {
    id: "ak-cells-40",
    short: "Three cells are filled during a run of 40 s",
    text: `${CELL_KEYS} The second and the third cell are empty. The offer has one line per cell; copied, a tab stands between the cells of a row and a line break between rows. Save puts each text into its own cell, and one ⌘Z takes all three back.`,
    fixture: "table-docx",
    body: (s, d, app) => cellsOffered(s, d.abs, holder(s, d, app), LONG_MS, "empty"),
  },
  {
    id: "ak-cells-text",
    short: "Three cells are filled during a run of 40 s, the last one has a text",
    text: `${CELL_KEYS} Copy gives all three texts; Save is off, the bar says why, and nothing is written.`,
    fixture: "table-docx",
    body: (s, d, app) => cellsOffered(s, d.abs, holder(s, d, app), LONG_MS, "text"),
  },
  {
    id: "ak-cells-changed",
    short: "Three cells are filled during a run of 40 s that writes one of them",
    text: `${CELL_KEYS} The agent writes the second cell meanwhile. Nothing is written, Save is off, and Copy gives all three texts.`,
    fixture: "table-docx",
    body: (s, d, app) => cellsOffered(s, d.abs, holder(s, d, app), LONG_MS, "changed"),
  },
  {
    id: "ak-cells-undo",
    short: "⌘Z behind a Tab during a run of 5 s",
    text: `"Z", Tab, ⌘Z, "W" in a table, a key every 250 ms. The Tab does not go on once the text before it is taken back: the "W" comes into the first cell, and the second cell keeps its text.`,
    fixture: "table-docx",
    body: (s, d, app) => cellsTakenBack(s, d.abs, holder(s, d, app), RUN_MS),
  },
];

const CASES: Case[] = [
  {
    id: "ak-writes",
    short: "The agent writes three times, the user types one paragraph further down",
    text: "While the agent rewrites a paragraph and puts two new ones behind it, one write after the other, the user types in the paragraph below. One offer comes, after the run. The file has all the agent's texts; Save puts the user's text into its own paragraph, which has moved by two.",
    fixture: "headings-docx",
    async body(s, d, app) {
      const rest = (await texts(d)).slice(3);
      s.must(same((await texts(d)).slice(0, 3), [HEAD, nth(1), nth(2)]), `the file before: ${show((await texts(d)).slice(0, 3))}`);
      await d.run.begin();
      await clickText(paraIndex(nth(2)), AT);
      const seen = watch();
      const writes = [
        [{ op: "set_text", block: 2, text: AGENT[0] }],
        [{ op: "insert_blocks", block: 3, position: "before", blocks: [AGENT[1]] }],
        [{ op: "insert_blocks", block: 4, position: "before", blocks: [AGENT[2]] }],
      ];
      // Beside the keys, as the agent does; one after the other.
      let agent: Promise<unknown> = Promise.resolve();
      await press(WORD, (i) => {
        const ops = i % 3 === 1 ? writes.shift() : undefined;
        if (ops) agent = agent.then(() => app.write(d.f, d.abs, ops));
      });
      await agent;
      s.must(!writes.length, "the agent wrote three times while the keys came");
      known(s, "after its writes");
      s.check(line() === "waiting", `the line says that the text waits (${line()})`);
      const theirs = [HEAD, ...AGENT, nth(2), ...rest];
      fileIs(s, (await texts(d)).slice(0, 6), theirs.slice(0, 6), "the agent's texts are in the file, the user's paragraph is as it was");
      await d.run.end(RUN_MS);
      await waitFor(bar, "the offer", WRITTEN_MS).catch(() => null);
      await settled();
      await sleep(QUIET_MS);
      seen.stop();
      const mine = `${HEAD}: đoạn 2 việt nam${nth(2).slice(`${HEAD}: đoạn 2`.length)}`;
      s.check(seen.offers === 1 && seen.early === 0, `one offer, after the run: ${seen.offers}, ${seen.early} of them during it`);
      s.check(kept() === nfc(mine), `the offer is the whole paragraph as typed: ${JSON.stringify(kept())}, expected ${JSON.stringify(mine)}`);
      s.check(!shown(seen).some((n) => n.claimed), `no notice during the run: ${told(shown(seen))}`);
      s.note(`notices: ${told(seen.notices)}`);
      s.check(same(await texts(d), theirs), "nothing is written unasked");
      await s.shot("agent-run-offer");
      const save = await waitFor(() => el("word-held-save") as HTMLButtonElement | null, "the save button", 5000);
      click(await waitFor(() => (save.disabled ? null : save), "the save button enabled", 10_000));
      await waitFor(() => !bar(), "the offer to go", WRITTEN_MS);
      const want = [HEAD, ...AGENT, mine, ...rest];
      const got = await becomes(d, want);
      s.check(same(got, want), `Save puts the text into its own paragraph; the file: ${show(got.slice(0, 6))}`);
    },
  },
  ...([
    ["ak-free", "No run: Telex, Enter, a word", null],
    ["ak-word", "A run of 5 s: Telex, Enter, a word", 0],
    ["ak-mid", "The run begins in the middle of the word", 5],
  ] as Array<[string, string, number | null]>).map(([id, short, begins]): Case => ({
    id,
    short,
    text: `The keys " vieejt nam", Enter, "moi" at 100 ms each. ${begins === null ? "Nobody else has the file: no line comes." : "One line says from the first key of the run to its end that the text waits, no notice comes for a key."} The file has exactly what was typed.`,
    fixture: "busy-keys-docx",
    async body(s, d) {
      if (begins === 0) await d.run.begin();
      await clickText(paraIndex(P1), 5);
      const seen = watch();
      const lines = new Set<string>();
      let stays: ReturnType<typeof lineStays> | null = null;
      let begun: Promise<void> | null = null;
      /** Keys pressed when the page first knew of the run. */
      let heard = -1;
      /** The file as the run found it: a key is saved 50 ms after it, so the start of the word is in it. */
      let found: Promise<string[]> | null = null;
      // Beside the keys: they do not wait until the page knows of the run.
      await press(LINES.slice(0, begins ?? 0));
      if (begins) begun = d.run.begin();
      await press(LINES.slice(begins ?? 0), (i) => {
        if (line()) lines.add(line()!);
        if (heard < 0 && claimed()) {
          heard = (begins ?? 0) + i + 1;
          found = texts(d);
        }
        // The page hears of a run that begins between two keys a little later.
        if (begins !== null && !stays && i >= (begins ? 3 : 0)) stays = lineStays("waiting");
      });
      await begun;
      if (begins !== null) {
        known(s, "after the last key");
        if (begins) {
          const inWord = heard > 0 && heard < WORD.length;
          s.check(inWord, `${inWord ? "" : "NOT MEASURED: "}the run begins in the middle of the word: known after key ${heard} of ${WORD.length}`);
        }
        const start = await (found ?? texts(d));
        if (!begins) fileIs(s, start, FILE, "nothing was typed before the run");
        fileIs(s, await texts(d), start, "nothing is written during the run");
        s.check(!!caretPt(), "the caret is there");
        await s.shot("agent-run-waiting");
        await d.run.end(RUN_MS);
      }
      const got = await becomes(d, TYPED);
      seen.stop();
      if (begins === null) s.check(!lines.size && !line(), `no line without a run: ${[...lines].join(", ") || "none"}`);
      else {
        const { looks, wrong } = stays!.stop();
        s.check(looks > 50 && !wrong, `the line says "waiting" as long as the file is claimed: ${wrong} of ${looks} looks found something else`);
        s.check(!line(), `the line goes with the claim (${line()})`);
      }
      s.check(!shown(seen).length, `no notice for a key: ${told(shown(seen))}`);
      s.note(`notices, also those never painted: ${told(seen.notices)}`);
      s.check(!seen.offers, `nothing is offered: ${seen.offers}`);
      fileIs(s, got, TYPED, "exactly what was typed");
    },
  })),
  {
    id: "ak-long",
    short: "A run of 40 s: the text is offered, no more keys, and then on",
    text: "After 30 s the line says that no more is taken: the caret is gone, the whole text stands in the bar, and further keys change neither it nor the file. When the file is free the caret is back and a key goes on into the text; Save writes all of it.",
    fixture: "busy-keys-docx",
    async body(s, d) {
      await d.run.begin();
      await clickText(paraIndex(P1), 5);
      const t0 = performance.now();
      await press(LINES);
      s.check(line() === "waiting", `the line says that the text waits (${line()})`);
      await waitFor(() => line() === "paused", "the line saying that no more is taken", WAITS_MS[1] + 2000).catch(() => null);
      const took = performance.now() - t0;
      s.check(line() === "paused" && took > WAITS_MS[0] && took < WAITS_MS[1], `it says so about 30 s after the keys: "${line()}" after ${(took / 1000).toFixed(1)} s`);
      known(s, "when the text is offered");
      const mine = TYPED.slice(0, 2).join("\n");
      const offered = () => s.check(kept() === nfc(mine), `the bar has the whole text: ${JSON.stringify(kept())}, expected ${JSON.stringify(mine)}`);
      offered();
      s.check(!caretPt(), "the caret is gone");
      await s.shot("agent-run-paused");
      await press([...letters(" xa"), "Backspace", "Enter"]);
      s.check(line() === "paused", `the line stays (${line()})`);
      offered();
      fileIs(s, await texts(d), FILE, "nothing is written during the run");
      known(s, "after the further keys");
      await d.run.end(LONG_MS);
      await waitFor(() => !line(), "the line to go", 5000).catch(() => null);
      s.check(!line(), `the line goes with the claim (${line()})`);
      await waitFor(caretPt, "the caret back", 5000).catch(() => null);
      s.check(!!caretPt(), "the caret is back");
      await press(letters("x"));
      const on = [TYPED[0], `moix${TAIL}`];
      s.check(kept() === nfc(on.join("\n")), `a key goes on into the text: ${JSON.stringify(kept())}`);
      fileIs(s, await texts(d), FILE, "nothing is written unasked");
      const save = el("word-held-save") as HTMLButtonElement | null;
      s.check(!!save && !save.disabled, "the text can be saved");
      if (!save) return;
      click(save);
      const want = [...on, ...REST];
      fileIs(s, await becomes(d, want), want, "Save writes all of it");
      s.check(!bar(), "the bar is gone");
    },
  },
  {
    id: "ak-same",
    short: "The agent changes the paragraph the user types in",
    text: "The agent writes the same paragraph during its run. The file keeps the agent's text unchanged, the user's is offered to be copied and cannot be saved over it.",
    fixture: "busy-keys-docx",
    async body(s, d, app) {
      await d.run.begin();
      await clickText(paraIndex(P1), 5);
      const seen = watch();
      await press(WORD);
      const theirs = "Agent viết lại đoạn này.";
      await app.write(d.f, d.abs, [{ op: "set_text", block: 1, text: theirs }]);
      known(s, "after its write");
      await d.run.end(RUN_MS);
      await waitFor(bar, "the offer", WRITTEN_MS).catch(() => null);
      await settled();
      await sleep(QUIET_MS);
      seen.stop();
      fileIs(s, await texts(d), [theirs, ...REST], "the agent's text is unchanged");
      s.check(kept() === nfc(`Trang việt nam${TAIL}`), `the user's text is offered: ${JSON.stringify(kept())}`);
      s.check(seen.offers === 1, `once: ${seen.offers}`);
      s.check(bar()?.dataset.state === "changed" && !el("word-held-save") && !!el("word-held-copy"), `it can be copied, not saved (${bar()?.dataset.state})`);
    },
  },
  {
    id: "ak-undo",
    short: "⌘Z while keys wait: only they go",
    text: "A letter is typed and saved before the run. During it a word is typed and taken back with ⌘Z: the line goes, and after the run the file still has the letter and nothing of the word.",
    fixture: "busy-keys-docx",
    async body(s, d) {
      const before = [`TrangA${TAIL}`, ...REST];
      await clickText(paraIndex(P1), 5);
      await press(letters("A"));
      const got = await becomes(d, before);
      s.must(same(got, before), `the letter is saved before the run: ${show(got)}`);
      await settled();
      const steps = wordView().editor.undoStack.value.length;
      await d.run.begin();
      await press(WORD);
      s.check(line() === "waiting", `the keys wait (${line()})`);
      fireKey("z", { meta: true });
      await waitFor(() => !line(), "the line to go", 2000).catch(() => null);
      known(s, "after ⌘Z");
      s.check(!line(), `nothing waits any more (${line()})`);
      await d.run.end(RUN_MS);
      await sleep(QUIET_MS);
      fileIs(s, await becomes(d, before), before, "the letter is still there, nothing of the word");
      s.check(!bar(), `nothing is offered: ${JSON.stringify(kept())}`);
      s.check(wordView().editor.undoStack.value.length === steps, "the letter's undo step is still there");
    },
  },
  {
    id: "ak-undo-letter",
    short: "Letters right after ⌘Z while keys wait",
    text: "A wrong word is typed during the run, taken back with ⌘Z, and the right one follows without a pause. The file gets the right one, whole, and nothing of the wrong one.",
    fixture: "busy-keys-docx",
    async body(s, d) {
      await d.run.begin();
      await clickText(paraIndex(P1), 5);
      await press(letters("sai"));
      s.check(line() === "waiting", `the keys wait (${line()})`);
      fireKey("z", { meta: true });
      await press(letters("moi"));
      known(s, "after the last key");
      await d.run.end(RUN_MS);
      const want = [`Trangmoi${TAIL}`, ...REST];
      fileIs(s, await becomes(d, want), want, "only the word behind ⌘Z");
      s.check(!bar(), `nothing is offered: ${JSON.stringify(kept())}`);
    },
  },
  {
    id: "ak-long-word",
    short: "The run ends in the middle of a word that is not taken any more",
    text: "The text is offered after 30 s. A word is typed then, and the file becomes free in the middle of it: no letter of it is taken, not even those behind the end of the run. After a pause a key goes on into the text.",
    fixture: "busy-keys-docx",
    async body(s, d) {
      await d.run.begin();
      await clickText(paraIndex(P1), 5);
      await press(WORD);
      await waitFor(() => line() === "paused", "the line saying that no more is taken", WAITS_MS[1] + 2000);
      const mine = `Trang việt nam${TAIL}`;
      s.must(kept() === nfc(mine), `the bar has the text: ${JSON.stringify(kept())}`);
      let freed: Promise<void> | null = null;
      let [during, behind] = [0, 0];
      for (let i = 0; i < 100 && behind < 5; i++) {
        // Free after five letters: some apps free the file at once, others seconds later.
        if (!claimed()) behind++;
        else if (++during === 5) freed = d.run.end(0);
        await press(letters("abcde"[i % 5]));
      }
      await freed;
      const across = during >= 5 && behind === 5;
      s.check(across, `${across ? "" : "NOT MEASURED: "}the run ends in the middle of the word: ${during} letters before, ${behind} behind`);
      s.check(kept() === nfc(mine), `no letter of the word is taken: ${JSON.stringify(kept())}`);
      fileIs(s, await texts(d), FILE, "nothing is written unasked");
      await sleep(PAUSED_MS);
      await press(letters("x"));
      s.check(kept() === nfc(`Trang việt namx${TAIL}`), `after a pause a key counts again: ${JSON.stringify(kept())}`);
    },
  },
  {
    id: "ak-format",
    short: "⌘B and letters for 10 s during a run: all wait, and are written bold behind it",
    text: "A format waits as a letter does. ⌘B is pressed during a run and letters are typed on behind it for 10 s without a pause. No notice comes, one line says that the keys wait, and nothing is offered. After the run every letter is in the file, bold, and the next one is written too.",
    fixture: "busy-keys-docx",
    async body(s, d) {
      await clickText(paraIndex(P1), 5);
      await settled();
      await d.run.begin();
      const bold = (xml: string) => xml.match(/<w:b(\s*\/|\s+w:val="(1|true|on)")/g)?.length ?? 0;
      const xml = await documentXml(d.abs);
      const seen = watch();
      const warned = () => !!el("word-edit-notice")?.classList.contains("warn");
      fireKey("b", { meta: true });
      const t0 = performance.now();
      let [word, slowest] = ["", 0];
      for (let last = t0; performance.now() - t0 < TYPED_ON_MS; ) {
        const c = "dam "[word.length % 4];
        await press(letters(c));
        word += c;
        slowest = Math.max(slowest, performance.now() - last);
        last = performance.now();
      }
      known(s, "after the last key");
      s.check(slowest < 1500, `${slowest < 1500 ? "" : "NOT MEASURED: "}typed without a pause: ${word.length} letters, ${slowest.toFixed(0)} ms at most between two`);
      s.check(!warned() && !shown(seen).length, `⌘B is not refused: ${told(shown(seen))}`);
      s.note(`notices, also those never painted: ${told(seen.notices)}`);
      s.check(line() === "waiting", `a line says that the keys wait (${line()})`);
      s.check((await documentXml(d.abs)) === xml, "nothing is written during the run");
      await s.shot("agent-run-format");
      await d.run.end(0);
      const want = [`Trang${word}${TAIL}`, ...REST];
      fileIs(s, await becomes(d, want), want, "every letter is written behind the run");
      await sleep(QUIET_MS);
      const now = bold(await documentXml(d.abs));
      s.check(now > bold(xml), `the letters are bold: ${bold(xml)} bold runs before, ${now} after`);
      s.check(!seen.offers, `nothing is offered: ${seen.offers}`);
      seen.stop();
      await press(letters("Z"));
      const next = [`Trang${word}Z${TAIL}`, ...REST];
      fileIs(s, await becomes(d, next), next, "a letter counts again");
    },
  },
  closeCase(false),
  closeCase(true),
  ...CELLS,
  ...(["Backspace", "Enter"] as const).flatMap((key) => [false, true].map((claim) => listCase(key, claim))),
  listCase("Backspace", false, true),
  listCase("Enter", false, true),
];

/** The tab is closed right after an Enter and a letter; `elsewhere`: with a click into the next paragraph between them. */
function closeCase(elsewhere: boolean): Case {
  const [NEXT] = REST;
  const want = nfc(elsewhere ? `TrangQ${NEXT.slice(5)}` : `Trang\nQ${TAIL}`);
  return {
    id: elsewhere ? "ak-close-click" : "ak-close",
    short: `Enter, ${elsewhere ? "a click into the next paragraph, " : ""}a letter during a run, and the tab is closed at once`,
    text: `The file is not written, neither then nor after the run. The app offers ${elsewhere ? "the letter in the paragraph it was typed in, or alone, and never on a line with another paragraph's text" : "the text, both paragraphs of it with the line break between them"}.`,
    fixture: "busy-keys-docx",
    async body(s, d, app) {
      const old = app.keptNotices();
      await d.run.begin();
      await clickText(paraIndex(P1), 5);
      const next = paraIndex(NEXT);
      if (elsewhere) await sleep(600); // Two clicks in a row are a double click.
      known(s, "before the keys");
      fireKey("Enter");
      if (elsewhere) await clickText(next, 5);
      fireChar("Q");
      await closeFile(d.f.path);
      const fresh = () => app.keptNotices().filter((n) => !old.includes(n));
      await waitFor(() => fresh().length, "the notice with the text", 10_000).catch(() => null);
      const got = nfc(fresh().join("\n"));
      const at = got.split("\n").find((l) => l.includes("Q")) ?? "";
      // The line has the notice's own words too, so "alone" is: no text of the file beside it.
      const alone = elsewhere && !!at && !/Trang|đoạn/.test(at);
      s.check(fresh().length === 1 && (got.includes(want) || alone), `one notice offers ${JSON.stringify(want)}${elsewhere ? ', or "Q" alone' : ""}: ${JSON.stringify(fresh())}`);
      s.check(got.split("Q").length === 2, `the letter is offered once: ${JSON.stringify(got)}`);
      await s.shot("agent-run-closed");
      fileIs(s, await texts(d), FILE, "nothing is written by closing");
      await d.run.release();
      // No page is open that would tell: the claim ends 3 s after the run.
      await sleep(3000 + QUIET_MS);
      fileIs(s, await texts(d), FILE, "nor after the run");
    },
  };
}

/** The list number of a paragraph; "" outside a list (`0` takes a paragraph out of its style's list). */
const numOf = (xml: string) => (/<w:numPr>[\s\S]*?<w:numId w:val="(\d+)"/.exec(xml)?.[1] ?? "").replace(/^0$/, "");

/** Every paragraph with its list number. */
const kind = (ps: BodyPara[]) => ps.map((p) => `${p.text || "∅"}${numOf(p.xml) ? ` [${numOf(p.xml)}]` : ""}`);

/** Backspace at the start of a list item, or Enter on an empty one: it leaves the list. `atOnce`: the caret comes from an
 * ordinary paragraph, and the key right behind the click, before the bar can have read the item. */
function listCase(key: "Backspace" | "Enter", claim: boolean, atOnce = false): Case {
  const [ABOVE, ITEM] = ["Bước con", "Bước hai"];
  return {
    id: `ak-list-${key === "Enter" ? "enter" : "back"}${claim ? "" : "-free"}${atOnce ? "-at-once" : ""}`,
    short: `${key === "Enter" ? "Enter on an empty list item" : "Backspace at the start of a list item"}${claim ? " during a run" : ", no run"}${atOnce ? ", right behind the click from an ordinary paragraph" : ""}`,
    text: `The item loses its number and stays a paragraph of its own${claim ? ", after the run" : ""}. Never are two paragraphs joined, nor is one added.`,
    fixture: "word-lists-docx",
    async body(s, d) {
      if (key === "Enter") {
        // An empty item behind "Bước hai", in the file before the run.
        await clickText(paraIndex(ITEM), Array.from(ITEM).length);
        await press(["Enter"]);
        await waitFor(async () => (await texts(d)).includes(""), "the empty item in the file", WRITTEN_MS);
        await settled();
      }
      const was = await paras(d);
      const at = key === "Enter" ? was.findIndex((p) => !p.text) : was.findIndex((p) => p.text === nfc(ITEM));
      s.must(at > 0 && !!numOf(was[at].xml), `the paragraph is a list item (${show(was.map((p) => p.text))})`);
      if (claim) await d.run.begin();
      if (key === "Backspace" && !atOnce) await clickText(paraIndex(ITEM), 0);
      if (atOnce) {
        const plain = was.findIndex((p) => p.text && !numOf(p.xml) && !/<w:pStyle /.test(p.xml));
        s.must(plain >= 0, "the file has an ordinary paragraph");
        await clickText(paraIndex(was[plain].text), 1);
        await settled();
        await sleep(600); // The bar has read it; and two clicks in a row are a double click.
      }
      const seen = watch();
      if (atOnce) {
        const { page, x, y } = await placePoint(at, 0);
        const el = wordView().el.querySelector<HTMLElement>(`.wpv-page[data-page="${page}"]`)!;
        const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: 1, pointerId: 1, pointerType: "mouse", isPrimary: true };
        el.dispatchEvent(new PointerEvent("pointerdown", init));
        window.dispatchEvent(new PointerEvent("pointerup", { ...init, buttons: 0 }));
        fireKey(key);
      } else await press([key]);
      if (claim) {
        known(s, "after the key");
        s.check(same(kind(await paras(d)), kind(was)), "nothing is written during the run");
        await d.run.end(RUN_MS);
      }
      await waitFor(async () => (await documentXml(d.abs)) && !numOf((await paras(d))[at]?.xml ?? ""), "the item out of its list", claim ? 6000 : WRITTEN_MS).catch(() => null);
      await settled();
      await sleep(QUIET_MS);
      seen.stop();
      const now = await paras(d);
      const [a, b] = [kind(was), kind(now)];
      const want = a.map((t, i) => (i === at ? was[at].text || "∅" : t));
      const done = same(b, want);
      const near = (ps: string[]) => ps.slice(at - 1, at + 3).join(" | ");
      s.check(done, `the item leaves its list: expected ${near(want)}; the file: ${near(b)}; ${now.length} paragraphs, before ${was.length}; notices: ${told(seen.notices)}`);
      s.check(!now.some((p) => p.text.startsWith(nfc(ABOVE)) && p.text !== nfc(ABOVE)), `"${ABOVE}" is not joined with the item`);
      s.check(!bar(), `nothing is offered: ${JSON.stringify(kept())}`);
    },
  };
}

export const wordAgentRunKeys = (app: AgentRunKeysApp): Scenario => ({
  ref: "w-agent-run-keys",
  title: "Keys typed while an agent's run has the file: they wait together, are written once, or offered",
  async run(h: Harness) {
    h.stepDeadlineMs = 120_000;
    const p: QaPlace = await projectWith(h, "Word agent run QA", CASES.map(({ id, fixture }): QaFixture => [fixture, DESK(id), [id]]));
    for (const c of CASES) {
      await h.step(c.id, c.short, c.text, async (s) => {
        const f: QaDocument = { projectId: p.project.id, path: DESK(c.id) };
        const d: Doc = { f, abs: p.abs(f.path), run: new Run(f) };
        await closeAll();
        await openFromTree(f.path);
        await wordReady();
        await waitFor(() => !wordView().layout.value?.partial, "the whole document laid out", 20_000);
        await wordIdle();
        s.must(!claimed(), "nobody has the file");
        try {
          await c.body(s, d, app);
          await verify(s, d);
        } finally {
          await d.run.release();
          // An app may keep a document open while a text of it is offered.
          const drop = byTestId("word-held-discard");
          if (drop) click(drop);
        }
      });
    }
  },
});
