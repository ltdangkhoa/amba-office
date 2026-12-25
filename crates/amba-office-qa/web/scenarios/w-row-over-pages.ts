/**
 * A selection where the order on the pages is not the order of the text: a table row that goes on on the
 * next page (the cell beside is drawn before the rest of the first one), its header row that is drawn again
 * there, and a page header that is drawn on every page. And ⌘C over a soft line break.
 *
 * The rule holds for both ways the page finds its places (the development switch `amba.dev.wordLines`):
 * what changed in the file was marked before. With text lines from the layout ("on") more is asked: all that
 * is marked changes, so a refusal is red (but for Delete across cells, `ACROSS_CELLS`), a drag from one page's header stays in it, and a copy has exactly
 * the marked letters and the line breaks. Without ("off") such a selection may be refused when a notice says
 * so, and the marks may cover more than what changes.
 *
 * The marks are read from the page as drawn, the result from the file on the disk.
 */
import { frames, sleep, testId, waitFor } from "../dom";
import { closeAll, fileBytes, officeVerify, openFromTree, projectWith, sameBytes, squash, zipPart } from "../files";
import { pickControl } from "../grid";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";
import { clickText, documentXml, forgetRefusals, noNotice, notice, paraIndex, paraText, paragraphs, refusals, runs, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import { dblclickPage, parasOf, pasteClip, recordClipboard, reveal, settled, type Clip } from "../wordHunt";

const BESIDE = "desk/O ben canh.docx";
const COPY = "desk/Hang lap lai.docx";
const HEADER = "desk/Dau moi trang.docx";
const BREAK = "desk/Xuong dong mem.docx";

const BODY_PART = "word/document.xml";
const HEADER_PART = "word/header1.xml";
const HEADER_TEXT = "Công ty Cổ phần Mẫu";
/** The first cell of the header row, typed on: its letters tell where a wrong one went. */
const HEAD_CELL = "R1C1 Nội dung";
/** Lines pasted behind "R2C1": the cell goes on on page 2. */
const LINES = Array.from({ length: 40 }, (_, i) => `Khoản ${String(i).padStart(2, "0")}`);
const LAST_LINE = LINES[LINES.length - 1];
const BROKEN = ["Dòng một", "Dòng hai sau ngắt mềm", "Dòng ba"];
const W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

const nfc = (t: string) => t.normalize("NFC");
const cps = (t: string) => Array.from(nfc(t));

// ─── The pages ───

interface Point {
  page: number;
  x: number;
  y: number;
}

const pageEl = (page: number) => wordView().el.querySelector<HTMLElement>(`.wpv-page[data-page="${page}"]`);
/** The page finds its places in the text lines of the layout. */
function linesOn(): boolean {
  const pages = Array.from({ length: wordView().layout.value?.pageCount ?? 0 }, (_, page) => wordView().textOf(page) as { lined?: unknown } | null);
  const read = pages.find(Boolean);
  if (!read) throw new Error("no page is read: it cannot be told how the page finds its places");
  return !!read.lined;
}

async function scrollTo(top: number, pages: number[]): Promise<void> {
  const body = await testId("word-pages-body", wordView().el);
  body.scrollTop = Math.max(0, top);
  await waitFor(() => pages.every((p) => pageEl(p)?.querySelector('[data-painted="true"]') && wordView().textOf(p)?.lines.length), `page ${pages.map((p) => p + 1).join(" and ")} painted`, 15_000);
  await frames(2);
}

/** The end of page 1 and the start of page 2 in the middle of the view. */
async function showBoth(): Promise<void> {
  const body = await testId("word-pages-body", wordView().el);
  await scrollTo(wordView().tops.value[1] - body.clientHeight / 2, [0, 1]);
}

type Line = NonNullable<ReturnType<ReturnType<typeof wordView>["probe"]["lines"]>>[number];

/** The offset in its paragraph a line begins at. */
function lineStart(l: Line, text: string): number {
  const at = nfc(text).indexOf(nfc(l.text).trim());
  if (at < 0) throw new Error(`the line "${l.text}" is not in its paragraph "${text}"`);
  return cps(nfc(text).slice(0, at)).length;
}

/** The point right before character `offset` of a paragraph as it is drawn on `page`: a repeated row has one on each. */
function pointAt(page: number, paragraph: number, offset: number): Point {
  const text = paraText(paragraph);
  const l = wordView().probe.lines(page)?.find((x) => x.paragraph === paragraph && offset >= lineStart(x, text) && offset <= lineStart(x, text) + cps(x.text).length);
  const box = pageEl(page)?.getBoundingClientRect();
  if (!l || !box) throw new Error(`no place ${paragraph}:${offset} on page ${page + 1}`);
  const chars = l.chars;
  const c = chars[offset - lineStart(l, text)];
  const x = c ? c.x0 + Math.min(1, (c.x1 - c.x0) / 4) : chars[chars.length - 1].x1 + 1;
  const s = wordView().scale.value;
  return { page, x: box.left + x * s, y: box.top + ((l.top + l.bottom) / 2) * s };
}

const pointer = (type: string, p: Point, more: PointerEventInit = {}) =>
  new PointerEvent(type, { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 0, buttons: 1, pointerId: 1, pointerType: "mouse", isPrimary: true, ...more });

async function press(p: Point, shiftKey = false): Promise<void> {
  // Clicks in a row at one spot count as a double click: keep them apart.
  await sleep(550);
  pageEl(p.page)!.dispatchEvent(pointer("pointerdown", p, { shiftKey }));
  window.dispatchEvent(pointer("pointerup", p, { shiftKey, buttons: 0 }));
  await frames(2);
  await sleep(120);
}

async function drag(a: Point, b: Point): Promise<void> {
  await sleep(550);
  pageEl(a.page)!.dispatchEvent(pointer("pointerdown", a));
  for (let i = 1; i <= 8; i++) {
    window.dispatchEvent(pointer("pointermove", { ...a, x: a.x + ((b.x - a.x) * i) / 8, y: a.y + ((b.y - a.y) * i) / 8 }));
    await frames(1);
  }
  window.dispatchEvent(pointer("pointerup", b, { buttons: 0 }));
  await frames(2);
  await sleep(120);
}

/** The marked letters: the offsets by paragraph. */
type Marks = Map<number, Set<number>>;

/** What each page marks as selected, read from the boxes drawn over its letters. */
async function markedOn(): Promise<Marks[]> {
  const v = wordView();
  const texts = paragraphs();
  const out: Marks[] = [];
  for (let page = 0; page < v.layout.value!.pageCount; page++) {
    await scrollTo(v.tops.value[page], [page]);
    const el = pageEl(page)!;
    const [r, s] = [el.getBoundingClientRect(), v.scale.value];
    const boxes = Array.from(el.querySelectorAll('[data-mark="sel"]'), (m) => m.getBoundingClientRect());
    const marks: Marks = new Map();
    for (const l of v.probe.lines(page) ?? []) {
      // Not of a paragraph the caret can go to now: the body while a header is open.
      if (l.paragraph === null || !l.text.trim()) continue;
      const y = r.top + ((l.top + l.bottom) / 2) * s;
      const start = lineStart(l, texts.get(l.paragraph) ?? "");
      l.chars.forEach((c, i) => {
        const x = r.left + ((c.x0 + c.x1) / 2) * s;
        if (!boxes.some((b) => x >= b.left && x <= b.right && y >= b.top && y <= b.bottom)) return;
        if (!marks.has(l.paragraph!)) marks.set(l.paragraph!, new Set());
        marks.get(l.paragraph!)!.add(start + i);
      });
    }
    out.push(marks);
  }
  return out;
}

function together(pages: Marks[]): Marks {
  const all: Marks = new Map();
  for (const m of pages) for (const [p, at] of m) all.set(p, new Set([...(all.get(p) ?? []), ...at]));
  return all;
}

/** The marked text, each unbroken piece of it on its own, in the order of the text. */
function pieces(marks: Marks): string[] {
  const out: string[] = [];
  for (const [p, at] of [...marks].sort((a, b) => a[0] - b[0])) {
    let piece = "";
    cps(paraText(p)).forEach((ch, i) => {
      if (at.has(i)) piece += ch;
      else if (piece) piece = (out.push(piece), "");
    });
    if (piece) out.push(piece);
  }
  return out;
}
const say = (marks: Marks[]) => marks.map((m, i) => `page ${i + 1}: ${pieces(m).map((t) => `"${t}"`).join(", ") || "nothing"}`).join("; ");

// ─── The file ───

interface Para {
  /** Its number in the layout. */
  index: number;
  chars: string[];
  bold: boolean[];
}
type FileText = Para[][];

/** Every paragraph of `parts`, table cells included: letters, and which are bold. */
async function read(abs: string, parts: string[]): Promise<FileText> {
  const l = wordView().layout.value!;
  return Promise.all(
    parts.map(async (part) => {
      const xml = await zipPart(abs, part);
      if (xml === null) throw new Error(`${part} missing`);
      const doc = new DOMParser().parseFromString(xml, "application/xml");
      return Array.from(doc.getElementsByTagNameNS(W, "p"), (p, i) => {
        const letters = runs(p, "b").flatMap((r) => Array.from(r.text, (ch) => ({ ch, on: r.on })));
        const story = part === BODY_PART ? -1 : (l.stories ?? []).findIndex((s) => s.part === part && s.index === i);
        return { index: part === BODY_PART ? i : (l.storyBase ?? NaN) + story, chars: letters.map((x) => x.ch), bold: letters.map((x) => x.on) };
      });
    }),
  );
}
const same = (a: FileText, b: FileText) => JSON.stringify(a.map((ps) => ps.map((p) => [p.chars, p.bold]))) === JSON.stringify(b.map((ps) => ps.map((p) => [p.chars, p.bold])));
const textOf = (ps: Para[]) => ps.map((p) => p.chars.join(""));

/** Whether `part` is `whole` with letters taken out. */
function leftOf(part: string[], whole: string[]): boolean {
  let i = 0;
  for (const ch of whole) if (i < part.length && part[i] === ch) i++;
  return i === part.length;
}

/** What changed though it was not marked; empty when all that changed was marked. `exact`: marked and not changed as well. */
function wrong(kind: "bold" | "delete", before: FileText, after: FileText, marks: Marks, exact: boolean): string[] {
  const bad: string[] = [];
  before.forEach((was, k) => {
    const now = after[k];
    if (kind === "bold") {
      if (JSON.stringify(textOf(was)) !== JSON.stringify(textOf(now))) return void bad.push("bold changed the text");
      was.forEach((p, i) => {
        const at = marks.get(p.index);
        const text = p.chars.join("");
        const turned = p.chars.map((_, c) => p.bold[c] !== now[i].bold[c]);
        const letters = (ok: (c: number) => boolean) => p.chars.filter((_, c) => ok(c)).join("");
        const unseen = letters((c) => turned[c] && !at?.has(c));
        const left = letters((c) => !turned[c] && !!at?.has(c));
        if (unseen) bad.push(`"${unseen}" of "${text}" changed and was not marked`);
        if (exact && left) bad.push(`"${left}" of "${text}" was marked and did not change`);
      });
      return;
    }
    // Paragraphs that were joined are compared as one text.
    const rows = was.length === now.length ? was.map((p, i) => [[p], now[i].chars] as const) : [[was, now.flatMap((p) => p.chars)] as const];
    for (const [ps, left] of rows) {
      const all = ps.flatMap((p) => p.chars);
      const kept = ps.flatMap((p) => p.chars.filter((_, c) => !marks.get(p.index)?.has(c)));
      const ok = leftOf(left, all) && (exact ? kept.join("") === left.join("") : leftOf(kept, left));
      if (!ok) bad.push(`"${all.join("").slice(0, 80)}" became "${left.join("").slice(0, 80)}", not marked was "${kept.join("").slice(0, 80)}"`);
    }
  });
  return bad;
}

// ─── The steps ───

async function open(path: string): Promise<void> {
  await closeAll();
  await openFromTree(path);
  await wordReady();
  await waitFor(() => !wordView().layout.value?.partial, "the whole document laid out", 20_000);
  await wordIdle();
}

/** The paragraphs of the file have the numbers of the layout: the marks and the file are compared by them. */
async function numbered(s: StepContext, abs: string, parts: string[]): Promise<void> {
  const texts = paragraphs();
  const off = (await read(abs, parts)).flat().filter((p) => p.chars.length && nfc(texts.get(p.index) ?? "") !== p.chars.join(""));
  s.must(!off.length, `the paragraphs of the file and of the pages have the same numbers${off.length ? `: ${off[0].index} is "${off[0].chars.join("")}" in the file, "${texts.get(off[0].index)}" on the page` : ""}`);
}

/** `table-docx` with a header row that is repeated and a second row that goes on on page 2, all by keys, clicks and the bar. */
async function buildTable(s: StepContext, abs: string, path: string): Promise<void> {
  await open(path);
  await clickText(paraIndex("R1C1"), 4);
  await typeText(HEAD_CELL.slice(4));
  // The whole paragraph: what is typed at the end of a run is a run of its own in the file.
  await waitFor(async () => parasOf(await documentXml(abs)).includes(nfc(HEAD_CELL)), "the header cell typed", 10_000);
  await wordIdle();
  await clickText(paraIndex(HEAD_CELL), 1);
  await pickControl("table", "headerRow");
  await waitFor(async () => /<w:tblHeader/.test(await documentXml(abs)), "the header row turned on", 10_000);
  await settled();
  await clickText(paraIndex("R2C1"), 4);
  await pasteClip(` ${LINES.join("\n")}`);
  await waitFor(async () => parasOf(await documentXml(abs)).includes(nfc(LAST_LINE)), "the lines pasted into the cell", 15_000);
  await waitFor(() => [...paragraphs().values()].some((t) => nfc(t) === LAST_LINE) && !wordView().layout.value?.partial, "the lines on the pages", 15_000);
  await settled();
  const pagesOf = (text: string) => wordView().layout.value!.fragments.filter((f) => f.paragraph === paraIndex(text)).map((f) => f.page);
  s.must(pagesOf("R2C1").includes(0) && pagesOf(LAST_LINE).every((p) => p > 0), `the first cell goes on on the next page (its start on ${pagesOf("R2C1").map((p) => p + 1)}, its end on ${pagesOf(LAST_LINE).map((p) => p + 1)})`);
  s.must(pagesOf("R2C2").join() === "0", "the cell beside it is on page 1");
  s.must(pagesOf(HEAD_CELL).includes(0) && pagesOf(HEAD_CELL).includes(1), "the header row is drawn again on page 2");
  await numbered(s, abs, [BODY_PART]);
}

/** The notice for a selection that cannot be deleted. The engine refuses one across table cells on purpose
 * (`src/docx/para_delete.rs`, "Siblings only"); Word empties the cells. */
const ACROSS_CELLS = "word_type_range_refused";

/** Does `act` and judges the file by what was marked, and what was said. `refusal`: the key of the one notice
 * that may come in place of a change; the file is then the same to the byte. */
async function judge(s: StepContext, what: string, kind: "bold" | "delete", abs: string, parts: string[], marks: Marks, act: () => Promise<void>, refusal?: string): Promise<boolean> {
  await noNotice().catch(() => null);
  forgetRefusals();
  const [before, bytes] = [await read(abs, parts), await fileBytes(abs)];
  await act();
  let seen = "";
  const changed = async () => !same(before, await read(abs, parts));
  await waitFor(async () => (seen ||= notice()) || (await changed()), "a change or a notice", 10_000).catch(() => null);
  await settled();
  seen ||= notice();
  const after = await read(abs, parts);
  const keys = refusals().flatMap((r) => (r.key ? [r.key] : []));
  if (same(before, after)) {
    if (refusal && keys.length) {
      const untouched = sameBytes(bytes, await fileBytes(abs));
      s.check(!!seen && keys.every((k) => k === refusal) && untouched, `${what}: refused on purpose, that is said, and the file is the same to the byte: "${seen || "nothing said"}" (${keys.join(", ")}), ${untouched ? "same" : "other"} bytes`);
    } else if (linesOn()) s.check(false, `${what}: with text lines all that is marked changes, but nothing changed in the file: "${seen || "nothing said"}" (${keys.join(", ") || "no refusal"})`);
    else s.check(!!seen, `${what}: nothing changed in the file, and that is said: "${seen}" (${keys.join(", ") || "no refusal"})`);
    return false;
  }
  const bad = wrong(kind, before, after, marks, linesOn());
  s.check(!bad.length, `${what}: what changed was marked${linesOn() ? ", and all that was marked changed" : ""}${bad.length ? `: ${bad.slice(0, 4).join("; ")}` : ""}`);
  if (seen) s.note(`${what}: the file changed and "${seen}" was shown`);
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `${what}: the Office verifier passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
  return true;
}

async function copied(): Promise<Clip> {
  const clip = recordClipboard();
  await wordKey("c", { meta: true });
  await waitFor(() => clip.text !== null, "⌘C to reach the clipboard", 5000).catch(() => null);
  return clip;
}

interface Tour {
  abs: string;
  parts: string[];
  select: () => Promise<void>;
  /** Over cells: copying takes the cells whole, as a table, more than the letters that are marked, and Delete may be refused. */
  cells?: boolean;
  /** Judges the marks by page. */
  marks?: (pages: Marks[]) => void;
}

/** Selects, then bold, ⌘C and Delete on that selection, and ⌘Z until the file is as before. */
async function tour(s: StepContext, what: string, t: Tour): Promise<void> {
  const steps = () => wordView().editor.undoStack.value.length;
  const [had, original] = [steps(), await read(t.abs, t.parts)];
  await t.select();
  let pages = await markedOn();
  s.note(`${what}, marked: ${say(pages)}`);
  s.must(together(pages).size > 0, `${what}: something is marked`);
  t.marks?.(pages);
  await s.shot();

  await judge(s, `${what}, bold`, "bold", t.abs, t.parts, together(pages), () => wordKey("b", { meta: true }));
  pages = await markedOn();
  if (!s.check(together(pages).size > 0, `${what}: the selection is still marked after ⌘B`)) {
    await t.select();
    pages = await markedOn();
  }

  const clip = await copied();
  // Page by page: without text lines the two copies of a row may be marked in different parts, and are copied so.
  const missing = pages.flatMap(pieces).filter((piece) => !squash(nfc(clip.text ?? "")).includes(squash(piece)));
  s.check(clip.text !== null && !missing.length, `${what}, ⌘C: the clipboard has what is marked${missing.length ? `, but not ${missing.slice(0, 3).map((m) => `"${m}"`).join(", ")}` : ""}`);
  if (linesOn() && !t.cells) s.check(nfc(clip.text ?? "") === pieces(together(pages)).join("\n"), `${what}, ⌘C: and nothing else: ${JSON.stringify(clip.text)}`);

  await judge(s, `${what}, Delete`, "delete", t.abs, t.parts, together(pages), () => wordKey("Delete"), t.cells ? ACROSS_CELLS : undefined);
  await s.shot("deleted");
  for (let n = steps(); n > had; n = steps()) {
    await wordKey("z", { meta: true });
    await waitFor(() => steps() < n, "⌘Z to take a step back", 10_000);
    await settled();
  }
  await waitFor(async () => same(original, await read(t.abs, t.parts)), "the file as before", 10_000).catch(() => null);
  s.check(same(original, await read(t.abs, t.parts)), `${what}: ⌘Z gives the text and its format back`);
}

const scenario: Scenario = {
  ref: "w-row-over-pages",
  title: "Word: only what is marked changes where a row, a header row or a header goes over the pages",
  async run(h: Harness) {
    h.stepDeadlineMs = 180_000;
    const p = await projectWith(h, "Word Row Over Pages QA", [
      ["table-docx", BESIDE, ["rop-1"]],
      ["table-docx", COPY, ["rop-2"]],
      ["hunt-hf-docx", HEADER, ["rop-3"]],
      ["word-edit-tai-lieu-ky-thuat", BREAK, ["rop-4"]],
    ]);
    const mode = (s: StepContext) => s.note(`text lines from the layout: ${linesOn() ? "on" : "off"}`);

    await h.step("rop-1", "From a cell that goes on on page 2 into the one beside it", "Bold, ⌘C and Delete change only what was marked. Delete across cells may be refused when that is said and the file stays the same to the byte; with text lines from the layout nothing else is refused, without them a refusal is said.", async (s) => {
      const abs = p.abs(BESIDE);
      await buildTable(s, abs, BESIDE);
      mode(s);
      await tour(s, "cell to cell", {
        abs,
        parts: [BODY_PART],
        cells: true,
        select: async () => {
          await scrollTo(0, [0]);
          await press(pointAt(0, paraIndex("R2C1"), 5));
          await press(pointAt(0, paraIndex("R2C2"), 3), true);
        },
      });
    });

    await h.step("rop-2", "From a header row into its copy on page 2", "In both directions: bold, ⌘C and Delete change only what was marked; with text lines from the layout nothing is refused, without them a refusal is said.", async (s) => {
      const abs = p.abs(COPY);
      await buildTable(s, abs, COPY);
      mode(s);
      for (const [what, from, to] of [["further left in the copy", 11, 6], ["further right in the copy", 6, 11]] as const) {
        await tour(s, what, {
          abs,
          parts: [BODY_PART],
          select: async () => {
            await showBoth();
            await press(pointAt(0, paraIndex(HEAD_CELL), from));
            await press(pointAt(1, paraIndex(HEAD_CELL), to), true);
          },
        });
      }
    });

    await h.step("rop-3", "Drag from the header of page 1 into that of page 2", "Only what was marked changes. With text lines from the layout only the first header is marked.", async (s) => {
      const abs = p.abs(HEADER);
      await open(HEADER);
      mode(s);
      const line = wordView().probe.lines(0)?.find((l) => nfc(l.text).trim() === HEADER_TEXT);
      s.must(!!line, "the header is on page 1");
      await dblclickPage(0, line!.x0 + 4, (line!.top + line!.bottom) / 2);
      await waitFor(() => wordView().stories.hfMode.value, "header mode", 10_000);
      await wordIdle();
      const parts = [BODY_PART, HEADER_PART];
      await numbered(s, abs, parts);
      await tour(s, "header to header", {
        abs,
        parts,
        select: async () => {
          await showBoth();
          await drag(pointAt(0, paraIndex(HEADER_TEXT), 3), pointAt(1, paraIndex(HEADER_TEXT), 10));
        },
        marks: ([first, ...rest]) => {
          s.check(first.size > 0, "the header of page 1 is marked");
          if (linesOn()) s.check(rest.every((m) => !m.size), `the other pages mark nothing (${say(rest)}, counted from page 2)`);
        },
      });
    });

    await h.step("rop-4", "⌘C over a soft line break", "The clipboard has the lines. With text lines from the layout each break is a line break there; without, a blank may stand for it.", async (s) => {
      const abs = p.abs(BREAK);
      await open(BREAK);
      mode(s);
      const before = await documentXml(abs);
      const para = paraIndex(BROKEN[0]);
      await reveal(para);
      const pageNo = wordView().layout.value!.fragments.find((f) => f.paragraph === para)!.page;
      await scrollTo(wordView().tops.value[pageNo], [pageNo]);
      const lines = (wordView().probe.lines(pageNo) ?? []).filter((l) => l.paragraph === para);
      s.must(lines.map((l) => nfc(l.text).trim()).join("|") === BROKEN.join("|"), `the three lines are on one page: ${lines.map((l) => l.text).join(" | ")}`);
      const box = pageEl(pageNo)!.getBoundingClientRect();
      const k = wordView().scale.value;
      const at = (l: Line, x: number): Point => ({ page: pageNo, x: box.left + x * k, y: box.top + ((l.top + l.bottom) / 2) * k });
      await press(at(lines[0], lines[0].x0 + 1));
      await press(at(lines[2], lines[2].x1 + 1), true);
      await s.shot();
      const { text } = await copied();
      const got = nfc(text ?? "");
      if (linesOn()) s.check(got === BROKEN.join("\n"), `the clipboard has the lines and their breaks: ${JSON.stringify(text)}`);
      else s.check(got.split(/\s+/).join(" ").trim() === BROKEN.join(" "), `the clipboard has the lines, apart from one another: ${JSON.stringify(text)}`);
      await wordIdle();
      s.check((await documentXml(abs)) === before, "copying changes nothing in the file");
    });
  },
};

export default scenario;
