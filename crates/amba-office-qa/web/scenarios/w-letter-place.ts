/**
 * Letters typed into the middle of a line stand where the new page paints them: the text drawn over the page
 * while the file is written and the page painted after it are compared letter by letter, at three zooms. The new
 * pages are kept back until the layout has answered for the typed text and its letters were read.
 *
 * WebKit paints a letter on halves and thirds of a pixel, so a run that is a twentieth of a pixel off can have letters
 * half a pixel off. Whether it does so alike for a canvas and for SVG text is its own matter: the run typed is
 * first drawn on a canvas of its own, where the page draws it as SVG. How far a letter moves there is
 * WebKit's part (nothing, when this was written), and only what the painted page adds to it is ours.
 *
 * Compared are pictures of the page (`inkPlace`). Each step first proves on letters moved by a known part of
 * a pixel that this is exact enough; where it is not, the step fails with that and judges nothing else. Arabic
 * letters are joined: there whole words are compared.
 *
 * And the first key typed into a line moves none of its letters: the page before it, the text drawn over it
 * and the new page are compared, in a line full of pairs a canvas kerns on its own and the layout does not.
 */
import { invoke } from "@tauri-apps/api/core";
import { byTestId, click, frames, waitFor } from "../dom";
import { FALLBACK, fallbackStatus, holdFallback, mustBeUnloaded } from "../fallbackFont";
import { closeFile, openFromTree, projectWith } from "../files";
import type { Harness, StepContext } from "../harness";
import { apart, fontOf, inkOf, lettersOf, pictureOf, toldTo, useFont } from "../inkPlace";
import type { QaPlace } from "../host";
import { withPagesHeld } from "../pagesHeld";
import type { Scenario } from "../scenario";
import { docxOf } from "../storedZip";
import { clickText, fileShows, paragraphs, paraIndex, paraText, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import { traceIpc, typedAnswered, viewPainted } from "../wordFeel";
import { bytesOf, caretPt, settled } from "../wordHunt";

export interface LetterPlaceApp {
  /** The commands that lay a document out: their answers are kept back. */
  layoutCommands: readonly string[];
  /** The command that answers with the lines of typed text. */
  typedCommand: string;
  /** Writes a file into the project; without it the step with a document of its own is left out. */
  writeFile?: (place: QaPlace, rel: string, bytes: Uint8Array) => Promise<void>;
}

const FILE = "desk/Cho dung cua chu.docx";
const KERNED = "desk/Dong co kern.docx";
const P1 = "Đoạn một của bài kiểm tra.";
/** How far, in pixels of the screen, a letter may be from where WebKit paints the same run by itself: the smallest step
 * that can be told on a screen of one pixel to one, an eighth, for each of the two places compared. */
const BOUND = 0.25;
/** How well a known place has to be found for that. */
const EXACT = 0.125;
/** Without letter pairs a face draws as one sign (fi, ti, tt): their parts cannot be told apart. */
const TEXTS: Array<[id: string, name: string, text: string, typed: string]> = [
  ["latin", "Latin with kerning", "AVAVA Tomorrow We Value Your Van, AWAY To Yale Wave", "AVo"],
  ["viet", "Vietnamese", "Doanh số quý này vượt kế hoạch của năm và còn cao hơn nữa", "ượẫ"],
  ["arabic", "Arabic", "السلام عليكم ورحمة الله وبركاته يوم جديد", "نور"],
  ["digits", "Digits", "1.234.567,89 0471 1117 9041 77.411,20 3141 5926 5358", "471"],
];
/** Ink left uncovered from which on it is another sign; the same one leaves up to a tenth. */
const OTHER = 0.3;
const ZOOMS = [100, 125, 200];
const PAIRS = "AVATAR To Yale: WAVE, Tomorrow AVATAR";

const signs = (t: string) => Array.from(t.normalize("NFC").replace(/\s/g, "")).sort().join("");
const pageBox = (page: number) => wordView().el.querySelector<HTMLElement>(`.wpv-page[data-page="${page}"] .word-page`)!.getBoundingClientRect();

/** The window as it is on the screen, without the caret, which stands between letters. */
async function picture(h: Harness, s: StepContext, name: string) {
  const hide = document.head.appendChild(document.createElement("style"));
  hide.textContent = "[data-caret] { visibility: hidden !important; }";
  try {
    await frames(3);
    const file = await invoke<string>("qa_snapshot", { name });
    s.shots.push(file);
    return await pictureOf(await bytesOf(`${h.config.outDir}/${file}`));
  } finally {
    hide.remove();
  }
}

/** Whether a letter is to be seen on `page`: at a large zoom a line goes on outside the window and under the panels beside the page. */
const seenOn = (page: number) => ({ box }: { box: DOMRect }) => [box.left - 4, box.right + 4].every((x) => document.elementFromPoint(x, box.y + box.height / 2)?.closest(`.wpv-page[data-page="${page}"]`));

/** What the page draws as `line`, on a canvas like the page's over it, as its painter draws a run. */
function onCanvas(line: SVGTextElement, page: number): HTMLCanvasElement {
  const own = wordView().el.querySelector<HTMLCanvasElement>(`.wpv-page[data-page="${page}"] canvas.word-page-canvas`)!;
  const box = own.getBoundingClientRect();
  const copy = document.createElement("canvas");
  Object.assign(copy, { width: own.width, height: own.height });
  copy.style.cssText = `position: fixed; left: ${box.x}px; top: ${box.y}px; width: ${box.width}px; height: ${box.height}px; z-index: 2147483647; pointer-events: none;`;
  // Pairs are kerned as in the line drawn: WebKit goes by the style of an element in the document.
  copy.style.fontKerning = getComputedStyle(line.querySelector("tspan") ?? line).fontKerning;
  document.body.appendChild(copy);
  const ctx = copy.getContext("2d")!;
  ctx.fillStyle = "#fff";
  ctx.fillRect(0, 0, copy.width, copy.height);
  const m = line.getScreenCTM()!;
  const per = own.width / box.width;
  ctx.setTransform(m.a * per, 0, 0, m.d * per, (m.e - box.x) * per, (m.f - box.y) * per);
  for (const run of Array.from(line.querySelectorAll("tspan"))) {
    useFont(ctx, fontOf(run));
    ctx.fillStyle = run.getAttribute("fill") ?? "#000";
    ctx.fillText(run.textContent ?? "", Number(run.getAttribute("x")), Number(run.getAttribute("y")));
  }
  return copy;
}

/** The zoom sits in the preview header, one for each open tab: the last one is the tab opened last. */
const bar = (id: string) => byTestId(id, wordView().el) ?? [...document.querySelectorAll<HTMLElement>(`[data-testid="${id}"]`)].pop()!;

async function zoomTo(percent: number) {
  const now = () => parseInt(bar("word-pages-zoom").textContent ?? "", 10);
  for (let i = 0; i < 20 && now() !== percent; i++) {
    const before = now();
    click(bar(before < percent ? "word-pages-zoom-in" : "word-pages-zoom-out"));
    await waitFor(() => now() !== before, "the zoom", 5000);
  }
  if (now() !== percent) throw new Error(`no zoom of ${percent} %`);
  await waitFor(viewPainted, "the pages at the new zoom", 10_000);
  await frames(3);
}

/** The line the page draws over itself that says `text`. */
const drawnLine = (text: string) => [...wordView().el.querySelectorAll<SVGTextElement>('svg[data-patch="true"] text')].find((t) => signs(t.textContent ?? "") === signs(text));
const patchGone = () => waitFor(() => viewPainted() && !wordView().el.querySelector('svg[data-patch="true"]'), "the new page painted", 15_000);

/** One letter typed behind `text`, the last line: how far those before it are from where the page had them. */
async function firstKey(h: Harness, s: StepContext, app: LetterPlaceApp, text: string, zoom: number): Promise<string> {
  await zoomTo(zoom);
  const now = `${text}x`;
  await clickText(paraIndex(text.slice(0, 6)), Array.from(text).length);
  await patchGone();
  // The page scrolls to a caret that moved: before the pictures, not with the letter.
  await wordKey("ArrowLeft");
  await wordKey("ArrowRight");
  await frames(3);
  const pictures: [when: string, of: CanvasRenderingContext2D][] = [["before the key", await picture(h, s, `pairs-${zoom}-before`)]];
  let letters: ReturnType<typeof lettersOf> = [];
  let [page, font] = [0, ""];
  const places: DOMRect[] = [pageBox(caretPt()?.page ?? 0)];
  await withPagesHeld(app.layoutCommands, async () => {
    const t0 = performance.now();
    await typeText("x");
    const line = await waitFor(() => drawnLine(now), `${zoom} %: the line drawn with the typed letter`, 5000);
    page = Number(line.closest<HTMLElement>(".wpv-page")!.dataset.page);
    places.push(pageBox(page));
    font = fontOf(line.querySelector("tspan")!);
    // The last one is the typed one.
    letters = lettersOf(line).slice(0, -1).filter(seenOn(page));
    pictures.push(["typed", await picture(h, s, `pairs-${zoom}-typed`)]);
    s.must(await typedAnswered(t0, undefined, app.typedCommand), `${zoom} %: the layout has answered for the typed letter`);
    pictures.push(["answered", await picture(h, s, `pairs-${zoom}-answered`)]);
  });
  await settled();
  await patchGone();
  await frames(3);
  places.push(pageBox(page));
  pictures.push(["on the new page", await picture(h, s, `pairs-${zoom}-after`)]);
  s.must(places.every((p) => p.x === places[0].x && p.y === places[0].y), `${zoom} %: the page has not been scrolled between the pictures`);
  s.must(letters.length >= 15, `${zoom} %: ${letters.length} letters of the line are to be seen (at least 15)`);
  const [[, first], ...later] = pictures;
  const k = first.canvas.width / window.innerWidth;
  // Kerned or not, the end of the line is some pixels apart.
  const most = Math.ceil(2 * k);
  const edge = 2 * most + 2;
  const size = 11 * (zoom / 100) * (96 / 72) * k;
  const error = Math.max(...[...new Set(letters.map((l) => l.text))].slice(0, 12).map((t) => toldTo(t, font.replace(/[\d.]+px/, `${size}px`), most))) / k;
  s.must(error <= EXACT, `${zoom} %: a letter's place is told to ${error.toFixed(2)} px (needed: ${EXACT} px, to judge ${BOUND} px)`);
  for (const [when, picked] of later) {
    const found = letters.map(({ text: letter, box }) => {
      const area = [Math.floor(box.x * k) - edge, Math.floor(box.y * k) - edge, Math.ceil(box.width * k) + 2 * edge, Math.ceil(box.height * k) + 2 * edge] as const;
      const by = apart(inkOf(first, ...area), inkOf(picked, ...area), most);
      return { letter, off: Math.max(Math.abs(by.x), Math.abs(by.y)) / k, rest: by.rest };
    });
    const worst = found.reduce((a, b) => (b.off > a.off ? b : a));
    s.check(worst.off <= BOUND && found.every((f) => f.rest <= OTHER), `${zoom} %, ${when}: all ${found.length} letters before the typed one are where they were, to ${BOUND} px (the farthest, "${worst.letter}", ${worst.off.toFixed(2)} px; ink left over at most ${Math.max(...found.map((f) => f.rest)).toFixed(2)})`);
  }
  return now;
}

async function compare(h: Harness, s: StepContext, app: LetterPlaceApp, id: string, text: string, typed: string, zoom: number): Promise<string> {
  await zoomTo(zoom);
  const i = paraIndex(text.slice(0, 5));
  const at = Array.from(text).length >> 1;
  await clickText(i, at);
  const now = [...Array.from(text).slice(0, at), typed, ...Array.from(text).slice(at)].join("");
  let letters: ReturnType<typeof lettersOf> = [];
  let [drawn, control]: (CanvasRenderingContext2D | null)[] = [];
  let page = 0;
  let where = new DOMRect();
  let font = "";
  await withPagesHeld(app.layoutCommands, async () => {
    const t0 = performance.now();
    await typeText(typed);
    s.must(await typedAnswered(t0, undefined, app.typedCommand), `${zoom} %: the layout has answered for the typed text`);
    // An answer's runs stand from left to right, without the spaces between them.
    const line = [...wordView().el.querySelectorAll<SVGTextElement>('svg[data-patch="true"] text')].find((t) => signs(t.textContent ?? "") === signs(now));
    s.must(!!line, `${zoom} %: the line is drawn as one, with the typed letters`);
    page = Number(line!.closest<HTMLElement>(".wpv-page")!.dataset.page);
    where = pageBox(page);
    font = fontOf(line!.querySelector("tspan")!);
    letters = lettersOf(line!).filter(seenOn(page));
    drawn = await picture(h, s, `${id}-${zoom}-drawn`);
    const copy = onCanvas(line!, page);
    try {
      control = await picture(h, s, `${id}-${zoom}-control`);
    } finally {
      copy.remove();
    }
  });
  await settled();
  await waitFor(() => viewPainted() && !wordView().el.querySelector('svg[data-patch="true"]'), "the new page painted", 15_000);
  await frames(3);
  const [before, after] = [where, pageBox(page)];
  s.must(before.x === after.x && before.y === after.y, `${zoom} %: the page has not been scrolled between the pictures`);
  const painted = await picture(h, s, `${id}-${zoom}-painted`);
  const few = id === "arabic" ? 3 : 15;
  s.must(letters.length >= few, `${zoom} %: ${letters.length} letters or words of the line are in the window (at least ${few})`);
  /** Pixels of the picture to one of the screen. */
  const k = painted.canvas.width / window.innerWidth;
  const most = Math.ceil(1.5 * k);
  const size = 11 * (zoom / 100) * (96 / 72) * k;
  const error = Math.max(...[...new Set(letters.map((l) => l.text))].slice(0, 12).map((t) => toldTo(t, font.replace(/[\d.]+px/, `${size}px`), most))) / k;
  s.must(error <= EXACT, `${zoom} %: a letter's place is told to ${error.toFixed(2)} px (needed: ${EXACT} px, to judge ${BOUND} px)`);
  const edge = 2 * most + 2;
  const found = letters.map(({ text: letter, box }) => {
    const area = [Math.floor(box.x * k) - edge, Math.floor(box.y * k) - edge, Math.ceil(box.width * k) + 2 * edge, Math.ceil(box.height * k) + 2 * edge] as const;
    const from = inkOf(drawn!, ...area);
    const [by, self] = [painted, control!].map((to) => apart(from, inkOf(to, ...area), most));
    const long = (x: number, y: number) => Math.max(Math.abs(x), Math.abs(y)) / k;
    return { letter, off: long(by.x - self.x, by.y - self.y), all: long(by.x, by.y), self: long(self.x, self.y), rest: Math.max(by.rest, self.rest) };
  });
  const worst = found.reduce((a, b) => (b.off > a.off ? b : a));
  const other = found.filter((f) => f.rest > OTHER);
  const widest = (of: "all" | "self") => Math.max(...found.map((f) => f[of])).toFixed(2);
  s.check(!other.length, `${zoom} %: the page paints the same signs there${other.length ? `, but not for ${other.map((f) => `"${f.letter}"`).join(", ")}` : ""}`);
  s.check(worst.off <= BOUND, `${zoom} %: all ${found.length} are painted within ${BOUND} px of where WebKit puts the same run by itself; the farthest, "${worst.letter}", is ${worst.off.toFixed(2)} px off`);
  s.note(`${zoom} %: control (the same run, SVG against canvas) up to ${widest("self")} px; typed against painted up to ${widest("all")} px; beyond the control ${worst.off.toFixed(2)} px; told to ${error.toFixed(2)} px; ${k} pixels to one`);
  return now;
}

/** Caladea, which stands in for Cambria, lacks them; they are not as wide in the fallback as in the system's font. */
const LACKING = "ẫỡựộữạ";
const CAMBRIA = "desk/Chu Cambria.docx";
/** Caladea has all of it. */
const CAMBRIA_TEXT = "Doanh thu quy hai";

async function fallbackTyped(s: StepContext, app: LetterPlaceApp, place: QaPlace) {
  await holdFallback(s);
  mustBeUnloaded(s);
  await app.writeFile!(place, CAMBRIA, docxOf(`<w:p><w:r><w:rPr><w:rFonts w:ascii="Cambria" w:hAnsi="Cambria" w:cs="Cambria"/><w:sz w:val="24"/></w:rPr><w:t>${CAMBRIA_TEXT}</w:t></w:r></w:p>`));
  await openFromTree(CAMBRIA);
  await waitFor(() => [...paragraphs().values()].includes(CAMBRIA_TEXT), "the document in Cambria shown", 20_000);
  await wordReady();
  await zoomTo(200);
  const text = CAMBRIA_TEXT;
  await clickText(paraIndex(text), Array.from(text).length);
  mustBeUnloaded(s);
  const seen: { ms: number; status: string; caret: number; end: number }[] = [];
  let given = "";
  let typed = `${text}${LACKING}`;
  let quiet = 0;
  await withPagesHeld([...app.layoutCommands, app.typedCommand], async () => {
    const t0 = performance.now();
    // The caret and the letter are read in one turn, from before the browser can have the font.
    const look = () => {
      const line = drawnLine(typed);
      const caret = wordView().el.querySelector<HTMLElement>('[data-caret="true"]');
      if (!line || !caret) return;
      const last = [...line.querySelectorAll("tspan")].filter((x) => x.textContent?.trim()).pop()!;
      given = last.style.fontFamily || getComputedStyle(last).fontFamily;
      const range = document.createRange();
      range.selectNodeContents(last);
      const now = { ms: performance.now() - t0, status: fallbackStatus(), caret: caret.getBoundingClientRect().left, end: range.getBoundingClientRect().right };
      const was = seen[seen.length - 1];
      if (!was || was.status !== now.status || was.caret !== now.caret || was.end !== now.end) seen.push(now);
    };
    const watch = new MutationObserver(look);
    watch.observe(wordView().el, { subtree: true, childList: true, characterData: true, attributes: true });
    try {
      await typeText(LACKING);
      look();
      await waitFor(() => (look(), fallbackStatus() === "loaded"), `${FALLBACK} fetched by the browser`, 15_000).catch(() => null);
      for (let k = 0; k < 30; k++) {
        await frames(1);
        look();
      }
      quiet = seen.length;
      typed += "n";
      await typeText("n");
      await frames(3);
      look();
    } finally {
      watch.disconnect();
    }
    await s.shot();
  });
  await settled();
  await patchGone();
  s.note(`font of the typed letter: ${given}`);
  s.note(seen.map((x) => `${x.ms.toFixed(0)} ms ${x.status}: caret ${x.caret.toFixed(2)}, letter's end ${x.end.toFixed(2)}`).join("; "));
  s.must(/Caladea|Cambria/.test(given), "the letter is drawn in the font of its line");
  const [before, after, next] = [seen.find((x) => x.status !== "loaded"), seen[quiet - 1], seen[seen.length - 1]];
  s.must(!!before && after?.status === "loaded" && seen.length > quiet, `the letters are drawn before ${FALLBACK} is in, after it, and with the next one`);
  s.must(Math.abs(after.end - before!.end) > 2 * BOUND, `the width of the letters tells the two fonts apart (${(after.end - before!.end).toFixed(2)} px)`);
  // The bar of the caret stands a little beside the end.
  const off = (x: (typeof seen)[number]) => x.caret - x.end - (before!.caret - before!.end);
  s.note(`before the next key the caret is ${off(after).toFixed(2)} px from the end of the letters`);
  s.check(Math.abs(off(next)) <= 2 * BOUND, `with the next letter, typed once ${FALLBACK} is in, the caret stands at the end of the line: ${off(next).toFixed(2)} px from it`);
}

export const wordLetterPlace = (app: LetterPlaceApp): Scenario => ({
  ref: "w-letter-place",
  title: "Word: typed letters stand where the new page paints them",
  async run(h: Harness) {
    h.stepDeadlineMs = 180_000;
    traceIpc();
    let abs = "";
    let place: Awaited<ReturnType<typeof projectWith>>;
    const there = await h.step("lp-open", "Open the document", "It is laid out.", async () => {
      place = await projectWith(h, "Word letter place QA", [["edit-docx", FILE]]);
      abs = place.abs(FILE);
      await openFromTree(FILE);
      await wordReady();
    });
    if (!there) return;
    // Before any other text is typed: the Arabic line needs the font too.
    if (app.writeFile)
      await h.step("lp-fallback", "The first letters the font lacks", `A line in Cambria, "${LACKING}" typed behind it while the layout's answers are kept back. The browser fetches ${FALLBACK} for them by itself, the page hears of it, and with the next letter the caret stands at the end of the line: the widths taken from the system's font are not used any more.`, (s) => fallbackTyped(s, app, place));
    const opened = await h.step("lp-0", "Type the lines", "Four lines are typed below the first paragraph: Latin, Vietnamese, Arabic and digits.", async (s) => {
      // The helpers look at the document opened last; it is not there when the step above did not get to it.
      await closeFile(CAMBRIA).catch(() => undefined);
      await openFromTree(FILE);
      await waitFor(() => [...paragraphs().values()].some((t) => t.startsWith(P1)), "the first document shown again", 20_000);
      await wordReady();
      await clickText(paraIndex(P1), Array.from(P1).length);
      for (const [, , text] of TEXTS) {
        await wordKey("Enter");
        await wordIdle();
        await typeText(text);
        await wordIdle();
        await fileShows(abs, (ps) => ps.some((x) => x.text === text), `"${text}" written to the file`);
      }
      await s.shot();
    });
    if (!opened) return;
    for (const [id, name, first, typed] of TEXTS) {
      await h.step(`lp-${id}`, `${name}: typed into the middle of a line`, `Three letters are typed into the middle of the line at 100, 125 and 200 %. Each ${id === "arabic" ? "word" : "letter"} stands where the new page paints it, to a quarter of a pixel beyond what WebKit moves the same run by itself.`, async (s) => {
        let text = first;
        for (const zoom of ZOOMS) {
          text = await compare(h, s, app, id, text, typed, zoom);
          await fileShows(abs, (ps) => ps.some((x) => x.text.normalize("NFC") === text.normalize("NFC")), "the letters in the file");
        }
      });
    }
    await h.step("lp-first-key", "The first key moves nothing", `"${PAIRS}" is typed below and painted; one letter is typed behind it at 100, 125 and 200 %. The letters before it are where the page had them: with the letter just typed, with the layout's answer and on the new page.`, async (s) => {
      const last = TEXTS[TEXTS.length - 1][2];
      const i = [...paragraphs()].find(([, t]) => t.slice(-8) === last.slice(-8))?.[0];
      s.must(i !== undefined, "the last line typed");
      await clickText(i!, Array.from(paraText(i!)).length);
      await wordKey("Enter");
      await wordIdle();
      await typeText(PAIRS);
      await wordIdle();
      let text = PAIRS;
      for (const zoom of ZOOMS) {
        text = await firstKey(h, s, app, text, zoom);
        await fileShows(abs, (ps) => ps.some((x) => x.text === text), "the letter in the file");
      }
    });
    if (!app.writeFile) return;
    await h.step("lp-first-key-kerned", "The first key moves nothing in a line the layout kerns", `A document with "${PAIRS}" in Times New Roman, kerned from 1 point on (w:kern): one letter is typed behind it at 100, 125 and 200 %. The letters before it are where the page had them, as in the line above, which is not kerned.`, async (s) => {
      const rpr = '<w:rPr><w:rFonts w:ascii="Times New Roman" w:hAnsi="Times New Roman" w:cs="Times New Roman"/><w:kern w:val="2"/><w:sz w:val="22"/></w:rPr>';
      await app.writeFile!(place, KERNED, docxOf(`<w:p><w:r>${rpr}<w:t>${PAIRS}</w:t></w:r></w:p>`));
      await openFromTree(KERNED);
      await waitFor(() => [...paragraphs().values()].includes(PAIRS), "the kerned document shown", 20_000);
      await wordReady();
      let text = PAIRS;
      for (const zoom of ZOOMS) {
        text = await firstKey(h, s, app, text, zoom);
        await fileShows(place.abs(KERNED), (ps) => ps.some((x) => x.text === text), "the letter in the file");
      }
    });
  },
});
