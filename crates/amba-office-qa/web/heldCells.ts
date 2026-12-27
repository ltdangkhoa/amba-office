/**
 * Three cells of a table are filled while another writer has the file: "12", Tab, "34", ↓, "56". The
 * table is the 3x3 one of `table-docx` ("R1C1" to "R3C3"). Each text belongs to its own cell: in what
 * the app offers, in what it copies and in the file. The offer can be saved when the cell below is empty: in
 * a text there ↓ gives no certain place, and the texts can only be copied. Shared by `w-agent-run-keys` (an agent's run has
 * the file) and `w-busy-keys` (its lock is held).
 */
import { recordClipboard } from "./clipboard";
import { byTestId, click, sleep, waitFor } from "./dom";
import type { StepContext } from "./harness";
import { clickText, documentXml, paraIndex, paraText, wordView } from "./word";
import { fireChar, fireKey } from "./wordFeel";
import { settled } from "./wordHunt";

/** The writer that has the file. */
export interface CellHolder {
  /** The page is not told who has the file: it learns it from the answer to a write, so Save stays on. */
  untold?: true;
  begin(): Promise<void>;
  /** Throws or checks that the file was not free since `begin`; `at` says when. */
  held(at: string): Promise<void> | void;
  /** Lets the file go `ms` after `begin` and waits until it is free. */
  end(ms: number): Promise<void>;
  /** The other program writes a cell of the table (0-based) meanwhile. */
  change(row: number, col: number, text: string): Promise<unknown>;
}

const TEXTS = [1, 2, 3].flatMap((r) => [1, 2, 3].map((c) => `R${r}C${c}`));
const OTHER = "Khác";
/** The places typed in: the first cell, the one beside it, the one below that. */
const PLACES = [0, 1, 4];
const KEY_MS = 250;
const WRITTEN_MS = 15_000;
const QUIET_MS = 2500;

const nfc = (s: string | null | undefined) => (s ?? "").normalize("NFC");
const show = (cells: string[]) => cells.map((t) => t || "∅").join(" | ");
const same = (a: string[], b: string[]) => a.length === b.length && a.every((t, i) => t === nfc(b[i]));
/** The cells before the keys, and what each place typed in has to have after them. Tab selects the text of the
 * cell it goes to, so "34" takes its place. ↓ keeps the caret's place across, so "56" stands somewhere in the
 * text of the cell below; an offer that cannot tell the place has the typed letters alone. */
interface Table {
  was: string[];
  filled(cells: string[]): boolean;
  own(texts: string[]): boolean;
  want: string;
}
function table(empty: boolean): Table {
  const was = TEXTS.map((t, i) => (empty && (i === PLACES[1] || i === PLACES[2]) ? "" : t));
  const below = was[PLACES[2]];
  const rules: Array<(t: string) => boolean> = [(t) => t === `${was[0]}12`, (t) => t === "34", (t) => t.length === below.length + 2 && t.includes("56") && t.replace("56", "") === below];
  return {
    was,
    filled: (cells) => cells.length === was.length && cells.every((t, i) => (PLACES.includes(i) ? rules[PLACES.indexOf(i)](t) : t === was[i])),
    own: (texts) => texts.length === rules.length && texts.every((t, i) => rules[i](t) || (i === 2 && t === "56")),
    want: `${was[0]}12, 34, ${below ? `and ${below} with "56" in it (offered: or "56" alone)` : "56"}`,
  };
}

const el = (id: string) => byTestId(id, wordView().el);
const bar = () => el("word-held");
/** The lines of the offer: an element each, or one text with line breaks. */
function offered(): string[] {
  const t = el("word-held-text");
  if (!t) return [];
  return (t.children.length ? Array.from(t.children, (c) => c.textContent ?? "") : (t.textContent ?? "").split("\n")).map(nfc);
}
const savable = () => {
  const b = el("word-held-save") as HTMLButtonElement | null;
  return !!b && !b.disabled;
};

/** The texts of the table's cells in the file, row after row. */
async function cellsOf(abs: string): Promise<string[]> {
  const doc = new DOMParser().parseFromString(await documentXml(abs), "application/xml");
  const all = (n: Element, name: string) => Array.from(n.getElementsByTagNameNS("*", name));
  return Array.from(doc.getElementsByTagNameNS("*", "tc"), (c) => nfc(all(c, "p").map((p) => all(p, "t").map((t) => t.textContent ?? "").join("")).join("\n")));
}

/** Presses the keys in the first cell, one every 250 ms. */
async function fill() {
  await clickText(paraIndex(TEXTS[0]), TEXTS[0].length);
  for (const k of ["1", "2", "Tab", "3", "4", "ArrowDown", "5", "6"]) {
    if (k.length === 1) fireChar(k);
    else fireKey(k);
    await sleep(KEY_MS);
  }
}

/** Empties the second and the fifth cell before anybody has the file, and waits until the page has them so. */
async function emptied(s: StepContext, abs: string, holder: CellHolder) {
  const at = [PLACES[1], PLACES[2]].map((i) => paraIndex(TEXTS[i]));
  for (const i of [PLACES[1], PLACES[2]]) await holder.change(Math.floor(i / 3), i % 3, "");
  await waitFor(() => at.every((p) => !paraText(p)) && !(wordView().editor as unknown as { fileBusy: { busy: { value: boolean } } }).fileBusy.busy.value, "the page with the empty cells", 15_000);
  await quiet();
  s.must(same(await cellsOf(abs), table(true).was), `the cells are empty: ${show(await cellsOf(abs))}`);
}

async function quiet() {
  await settled();
  await sleep(QUIET_MS);
}

/** Copies the offer: the cells of a row with a tab between them, the rows with a line break. */
async function copies(s: StepContext, own: Table["own"]) {
  const clip = recordClipboard();
  const b = el("word-held-copy");
  if (!b) return void s.check(false, "the offer can be copied");
  click(b);
  await waitFor(() => clip.text !== null, "the copied text", 3000).catch(() => null);
  const rows = nfc(clip.text).split("\n").map((r) => r.split("\t"));
  s.check(rows.length === 2 && rows[0].length === 2 && rows[1].length === 1 && own(rows.flat()), `copied are the two cells of the first row with a tab between them and the third behind a line break: ${JSON.stringify(clip.text)}`);
}

/** Nobody else has the file, or somebody for so short a time that the text waits and is written by itself. */
export async function cellsWritten(s: StepContext, abs: string, holder: CellHolder | null, ms = 0) {
  const { was, filled, want } = table(false);
  s.must(same(await cellsOf(abs), was), `the cells before: ${show(await cellsOf(abs))}`);
  await holder?.begin();
  await fill();
  if (holder) {
    await holder.held("after the last key");
    s.check(same(await cellsOf(abs), was), "nothing is written while the other has the file");
    await holder.end(ms);
  }
  await waitFor(async () => !!bar() || filled(await cellsOf(abs)), "the cells in the file", WRITTEN_MS).catch(() => null);
  await quiet();
  s.check(!bar(), `nothing is offered: ${JSON.stringify(offered())}`);
  const got = await cellsOf(abs);
  s.check(filled(got), `each text is in its own cell (${want}): ${show(got)}`);
  s.note(`the cells: ${show(got)}`);
}

/** Somebody has the file for longer than the text waits. `below`: the cell under the second one is empty, has a
 * text, or is empty and the other program writes the second one meanwhile. Only the first can be saved. */
export async function cellsOffered(s: StepContext, abs: string, holder: CellHolder, ms: number, below: "empty" | "text" | "changed") {
  const [changed, { was, filled, own, want }] = [below === "changed", table(below !== "text")];
  if (below !== "text") await emptied(s, abs, holder);
  s.must(same(await cellsOf(abs), was), `the cells before: ${show(await cellsOf(abs))}`);
  await holder.begin();
  await fill();
  await holder.held("after the last key");
  const file = [...was];
  if (changed) {
    file[PLACES[1]] = OTHER;
    await holder.change(0, 1, OTHER);
  }
  await holder.held("after the other program's write");
  s.must(same(await cellsOf(abs), file), `the file while the other has it: expected ${show(file)}; ${show(await cellsOf(abs))}`);
  await waitFor(bar, "the offer", ms).catch(() => null);
  if (holder.untold) s.check(!!bar(), "the texts are offered");
  else s.check(!!bar() && !savable(), `the texts are offered, and cannot be saved while the other has the file (offer ${bar() ? "there" : "missing"})`);
  await holder.held("until its end");
  await holder.end(ms);
  await quiet();
  const lines = offered();
  s.check(own(lines), `the offer has one line per place (${want}): ${JSON.stringify(lines)}`);
  s.check(same(await cellsOf(abs), file), `nothing is written unasked: ${show(await cellsOf(abs))}`);
  await s.shot(`held-cells-${below}`);
  if (!bar()) return;
  await copies(s, own);
  if (below !== "empty") {
    s.check(!savable(), changed ? "it cannot be saved: one of its cells is another writer's now" : "it cannot be saved: ↓ into a text gives no certain place");
    s.check(!!(el("word-held-why")?.textContent ?? "").trim(), "the bar says why");
    // Offered all the same: what a click would do counts more than the button.
    if (savable()) click(el("word-held-save")!);
    await quiet();
    s.note(`after that the bar says ${JSON.stringify(el("word-held-why")?.textContent ?? null)}, Save is ${savable() ? "on" : "off"}`);
    s.check(!!bar() && same(await cellsOf(abs), file), `the offer stays and the file is as it was: ${show(await cellsOf(abs))}`);
    return;
  }
  if (!savable()) return void s.check(false, "the offer can be saved");
  click(el("word-held-save")!);
  await waitFor(async () => !bar() && filled(await cellsOf(abs)), "the cells in the file", WRITTEN_MS).catch(() => null);
  await quiet();
  const got = await cellsOf(abs);
  s.check(filled(got), `Save puts each text into its own cell (${want}): ${show(got)}`);
  s.check(!bar(), `the offer goes: ${JSON.stringify(offered())}`);
  fireKey("z", { meta: true });
  await waitFor(async () => same(await cellsOf(abs), was), "the cells as they were", WRITTEN_MS).catch(() => null);
  await quiet();
  s.check(same(await cellsOf(abs), was), `one ⌘Z takes back all three: ${show(await cellsOf(abs))}`);
}

/** Save is pressed while the other still has the file, by a page that is not told. The texts wait again: all of them
 * are written when the file is free, or all are offered still. */
export async function cellsSavedEarly(s: StepContext, abs: string, holder: CellHolder, ms: number) {
  const { was, filled, own, want } = table(true);
  await emptied(s, abs, holder);
  await holder.begin();
  await fill();
  await waitFor(() => bar() && savable(), "the offer with Save", ms).catch(() => null);
  await holder.held("when Save is pressed");
  s.must(!!bar() && savable(), "the texts are offered with Save");
  click(el("word-held-save")!);
  await sleep(1000);
  await holder.held("after Save");
  s.check(same(await cellsOf(abs), was), `nothing is written while the other has the file: ${show(await cellsOf(abs))}`);
  await holder.end(ms);
  await waitFor(async () => filled(await cellsOf(abs)), "the cells in the file", WRITTEN_MS).catch(() => null);
  await quiet();
  const [got, lines] = [await cellsOf(abs), offered()];
  const done = filled(got) && !bar();
  s.check(done || (same(got, was) && own(lines)), `all texts are in their cells, or all are offered (${want}): ${show(got)}; offered ${JSON.stringify(lines)}`);
  s.note(done ? "written when the file was free" : "still offered");
}

/** A letter in the first cell, Tab and ⌘Z while somebody has the file: the letter is taken back and the caret is in the
 * first cell again, so the next letter goes there and the second cell keeps its text. `offer`: the text waits for too
 * long and is offered instead, without the letter that was taken back, and saved from there. */
export async function cellsTakenBack(s: StepContext, abs: string, holder: CellHolder, ms: number, offer = false) {
  const { was } = table(false);
  const want = was.map((t, i) => (i === PLACES[0] ? `${t}W` : t));
  s.must(same(await cellsOf(abs), was), `the cells before: ${show(await cellsOf(abs))}`);
  await holder.begin();
  await clickText(paraIndex(TEXTS[0]), TEXTS[0].length);
  for (const k of [() => fireChar("Z"), () => fireKey("Tab"), () => fireKey("z", { meta: true }), () => fireChar("W")]) {
    k();
    await sleep(KEY_MS);
  }
  await holder.held("after the last key");
  s.check(same(await cellsOf(abs), was), "nothing is written while the other has the file");
  if (offer) {
    await waitFor(bar, "the offer", ms).catch(() => null);
    await holder.held("when the text is offered");
    await holder.end(ms);
    await quiet();
    const lines = offered();
    s.check(same(lines, [`${was[PLACES[0]]}W`]), `only the last letter is offered, in the first cell: ${JSON.stringify(lines)}`);
    s.check(same(await cellsOf(abs), was), `nothing is written unasked: ${show(await cellsOf(abs))}`);
    if (!savable()) return void s.check(false, "the offer can be saved");
    click(el("word-held-save")!);
    await waitFor(() => !bar(), "the offer to go", WRITTEN_MS).catch(() => null);
  }
  await holder.end(ms);
  await waitFor(async () => !!bar() || !same(await cellsOf(abs), was), "a cell in the file", WRITTEN_MS).catch(() => null);
  await quiet();
  s.check(!bar(), `nothing is offered: ${JSON.stringify(offered())}`);
  s.check(same(await cellsOf(abs), want), `the last letter is in the first cell, the second keeps its text: expected ${show(want)}; ${show(await cellsOf(abs))}`);
}
