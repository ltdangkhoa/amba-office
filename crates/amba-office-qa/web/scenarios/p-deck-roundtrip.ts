/**
 * The Slides deck round trip: how far the slide editor is from "edit a real deck like
 * PowerPoint". A synthetic company deck (`qa_fixture` "deck-roundtrip-pptx", built at run time:
 * title and section layouts, the template theme,
 * multi-level bullets, a table, a native chart, a picture under a shape, a group, notes on slides
 * 1, 3 and 6) and a small PNG (`pic-png`) are put in a project and edited through the real UI
 * only: double-click typing, Tab, the floating format bar (⌘B, size, colour, centre), Chèn
 * (picture, table, chart), a table cell, ⌘[ and the selection box (move, resize), the notes
 * pane, the strip (⌘D, ⌥↑, Delete), ⌘Z / ⌘⇧Z; then the table menu (insert and delete rows
 * and columns), the caret crossing paragraphs and Enter / F2 on a selected shape. Every edit writes the file (the editor has no
 * separate save); the tab is then closed and reopened. After each write the Office verifier runs;
 * the last steps re-read the file with the crate (`pptx_slide_layout`) and the raw XML and diff
 * them against the expected effect of every step, plus strict package checks. An app
 * hands in its step that reads the saved deck back in a second reader (`deckRoundtrip`).
 * The scenario measures: a step that fails on a known gap stays failed and carries a note from
 * `KNOWN`, and the next steps still run.
 */
import { click, frames, press, sleep, testId, waitFor } from "../dom";
import { closeFile, fileBytes, officeVerify, openFromTree, projectWith, zipNames, zipPart } from "../files";
import type { Harness, StepContext } from "../harness";
import { hostCan } from "../host";
import { fileSlides, inView, pickThumb, stripKey, stripShows, viewer, written } from "../slides";
import type { Scenario } from "../scenario";

const FILE = "desk/AnPhat-Q4.pptx";
const PNG = "desk/new.png";
const EMU = 12_700;

/** Slide titles of the fixture, in order. */
const T = {
  cover: "Công ty An Phát",
  section: "Phần 1: Kết quả kinh doanh",
  bullets: "Điểm nổi bật",
  table: "Doanh thu theo vùng",
  chart: "Biểu đồ doanh thu",
  team: "Đội ngũ",
  plan: "Kế hoạch 2027",
};
const START = [T.cover, T.section, T.bullets, T.table, T.chart, T.team, T.plan];
/** After ⌘D on slide 3, ⌥↑ on the last slide and Delete on the copy. */
export const END = [T.cover, T.section, T.bullets, T.table, T.chart, T.plan, T.team];
export const TYPED = " (vượt kế hoạch)";
const NOTES = "Nhấn mạnh doanh thu và chi phí.";
const BOX = "Hộp ghi chú";
const PIC = "Ảnh đội ngũ";
/** The note box's xfrm in the fixture (EMU) and the drags of the move/resize step (points). */
const BOX_XFRM = { x: 3_800_000, y: 3_400_000, cx: 2_400_000, cy: 900_000 };
const MOVE = { dx: 60, dy: 30 };
const GROW = { dx: 40, dy: 20 };

/** Steps that fail on a known gap. */
const KNOWN: Record<string, string> = {};

interface Shape {
  id: string;
  name: string;
  element?: string;
  rect: { x: number; y: number; w: number; h: number };
}
interface Line {
  slide: number;
  shape: string;
  shapePara?: number | null;
  cell?: [number, number] | null;
  text: string;
  rect: { x: number; y: number; w: number; h: number };
}
interface Layout {
  width: number;
  height: number;
  slideCount: number;
  slides: Array<{ title: string; notes: string; shapes: Shape[] }>;
  texts: Line[];
}

/** The `a:p` blocks of a part with their pPr and runs. */
function paragraphs(xml: string): Array<{ ppr: string; runs: Array<{ rpr: string; text: string }>; text: string }> {
  return Array.from(xml.matchAll(/<a:p>(.*?)<\/a:p>/gs)).map((m) => {
    const runs = Array.from(m[1].matchAll(/<a:r>(.*?)<\/a:r>/gs)).map((r) => ({ rpr: r[1].match(/<a:rPr[^>]*?(?:\/>|>.*?<\/a:rPr>)/s)?.[0] ?? "", text: r[1].match(/<a:t>([^<]*)<\/a:t>/)?.[1] ?? "" }));
    return { ppr: m[1].match(/<a:pPr[^>]*?(?:\/>|>.*?<\/a:pPr>)/s)?.[0] ?? "", runs, text: runs.map((r) => r.text).join("") };
  });
}
/** The `a:xfrm` of the top-level `p:sp` named `name`. */
function xfrmOf(xml: string, name: string): { x: number; y: number; cx: number; cy: number } | null {
  const sp = Array.from(xml.matchAll(/<p:sp>(.*?)<\/p:sp>/gs)).find((m) => m[1].includes(`name="${name}"`))?.[1];
  const m = sp && /<a:off x="(-?\d+)" y="(-?\d+)"\/><a:ext cx="(\d+)" cy="(\d+)"\/>/.exec(sp);
  return m ? { x: +m[1], y: +m[2], cx: +m[3], cy: +m[4] } : null;
}
const near = (a: number, b: number, tol = 2 * EMU) => Math.abs(a - b) <= tol;
const dirOf = (p: string) => p.slice(0, p.lastIndexOf("/") + 1);
function resolve(base: string, target: string): string {
  if (target.startsWith("/")) return target.slice(1);
  const out = dirOf(base).split("/").filter(Boolean);
  for (const seg of target.split("/")) {
    if (seg === "..") out.pop();
    else if (seg !== ".") out.push(seg);
  }
  return out.join("/");
}

function pointer(type: string, x: number, y: number, target: EventTarget) {
  const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") || type.endsWith("move") ? 1 : 0, pointerId: 1, pointerType: "mouse", isPrimary: true };
  target.dispatchEvent(new (type.startsWith("pointer") ? PointerEvent : MouseEvent)(type, init));
}

export type Step = (id: string, short: string, text: string, body: (s: StepContext) => Promise<void>) => Promise<boolean>;

/** `reader`: `pdr-18`, for an app whose tests open the saved deck in a second reader; `step` runs a step as the others here. */
export const deckRoundtrip = (reader?: (h: Harness, at: { abs: string; step: Step }) => Promise<unknown>): Scenario => ({
  ref: "p-deck-roundtrip",
  title: "Deck round trip: edit a company deck like PowerPoint",
  async run(h: Harness) {
    h.stepDeadlineMs = 180_000;
    let abs = "";
    let pid = "";
    let n = START.length;
    let current: Uint8Array = new Uint8Array();
    const verdicts: string[] = [];
    let verified = 0;

    const layout = () => hostCan("slideLayout")({ projectId: pid, path: FILE }, "vi") as Promise<Layout>;
    const titles = async () => (await layout()).slides.map((s) => s.title.trim());
    /** The slide part of the slide titled `title` (the first one), read from disk. */
    async function xmlOf(title: string): Promise<string> {
      const i = (await titles()).indexOf(title);
      if (i < 0) throw new Error(`no slide titled "${title}"`);
      return (await zipPart(abs, (await fileSlides(abs))[i].part)) ?? "";
    }
    const indexOf = async (title: string) => {
      const i = (await titles()).indexOf(title);
      if (i < 0) throw new Error(`no slide titled "${title}"`);
      return i;
    };
    const main = () => viewer()!.querySelector<HTMLElement>('[data-testid="slides-main"]')!;
    const input = () => viewer()?.querySelector<HTMLTextAreaElement>('[data-testid="slide-typing-input"]') ?? null;
    const control = (id: string) => inView(`fb-${id}`) ?? document.querySelector<HTMLElement>(`[data-testid="fb-${id}"]`);

    async function verify(s: StepContext, after: string) {
      const v = await officeVerify(abs);
      verified++;
      if (v.problems.length) verdicts.push(`${after}: ${v.problems.join("; ")}`);
      s.check(!v.problems.length, `qa_office_check passes after ${after}${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    }
    /** Polls the file until `pred` holds on the slide part of `title`. */
    async function until(title: string, pred: (xml: string) => boolean, what: string, timeout = 15_000): Promise<string> {
      let last = "";
      try {
        await waitFor(async () => {
          last = await xmlOf(title).catch(() => "");
          return pred(last) || null;
        }, what, timeout);
      } catch {
        /* the caller checks `pred` on what is returned */
      }
      await sleep(250);
      current = await fileBytes(abs);
      return last;
    }
    async function toSlide(title: string) {
      await pickThumb(await indexOf(title));
      await sleep(300);
    }
    /** Client point of a slide point (points) on the slide shown. */
    async function client(x: number, y: number) {
      const l = await layout();
      const r = main().getBoundingClientRect();
      const k = r.width / l.width;
      return { x: r.left + x * k, y: r.top + y * k, k };
    }
    async function lineOf(title: string, pred: (l: Line) => boolean): Promise<Line> {
      const i = await indexOf(title);
      const line = (await layout()).texts.find((t) => t.slide === i && pred(t));
      if (!line) throw new Error(`no text line on "${title}" for this step`);
      return line;
    }
    /** A double-click on the line, as the WebView sends it; resolves with the typing textarea. */
    async function typeOn(line: Line): Promise<HTMLTextAreaElement> {
      const p = await client(line.rect.x + Math.min(line.rect.w / 4, 40), line.rect.y + line.rect.h / 2);
      const m = main();
      await sleep(600);
      for (let i = 0; i < 2; i++) {
        pointer("pointerdown", p.x, p.y, m);
        pointer("mousedown", p.x, p.y, m);
        pointer("pointerup", p.x, p.y, window);
        pointer("mouseup", p.x, p.y, m);
        pointer("click", p.x, p.y, m);
        await sleep(40);
      }
      pointer("dblclick", p.x, p.y, m);
      return waitFor(() => input(), "the typing textarea", 5000);
    }
    function select(ta: HTMLTextAreaElement, a: number, b: number) {
      ta.focus({ preventScroll: true });
      ta.setSelectionRange(a, b);
      ta.dispatchEvent(new Event("select", { bubbles: true }));
      ta.dispatchEvent(new KeyboardEvent("keyup", { key: "ArrowRight", bubbles: true }));
    }
    function typeText(ta: HTMLTextAreaElement, text: string) {
      for (const ch of Array.from(text)) {
        ta.dispatchEvent(new KeyboardEvent("keydown", { key: ch, bubbles: true, cancelable: true }));
        ta.setRangeText(ch, ta.selectionStart, ta.selectionEnd, "end");
        ta.dispatchEvent(new InputEvent("input", { inputType: "insertText", data: ch, bubbles: true }));
      }
    }
    async function leaveTyping() {
      const ta = input();
      if (ta) press("Escape", {}, ta);
      await waitFor(() => !input() && !inView("slide-typing-overlay"), "edit mode to end", 6000).catch(() => undefined);
      await sleep(250);
    }
    /** A bar button pressed as a person does (the mouse keeps the focus in the text). */
    async function clickBar(id: string) {
      let b = control(id);
      if (!b && inView("fb-more")) {
        click(inView("fb-more")!);
        await frames(2);
        b = control(id);
      }
      if (!b) throw new Error(`no ${id} control in the format bar`);
      pointer("mousedown", 0, 0, b);
      b.click();
      await frames(2);
    }
    /** A key on the slide view (not in a text field), as after a click on the slide. */
    const viewKey = (key: string, m: { meta?: boolean; shift?: boolean } = {}) => {
      (document.activeElement as HTMLElement | null)?.blur();
      const root = viewer()!;
      root.focus({ preventScroll: true });
      press(key, m, root);
    };
    /** Clicks the shape named `name` on the slide shown, at a point no later shape covers. */
    async function pickShape(name: string): Promise<Shape> {
      const l = await layout();
      const i = Number(inView("slides-thumbs")?.querySelector<HTMLElement>('.sdv-thumb[data-selected="true"]')?.dataset.slide ?? 0);
      const all = l.slides[i].shapes;
      const k = all.findIndex((x) => x.name === name);
      if (k < 0) throw new Error(`no shape "${name}" on slide ${i + 1}`);
      const sh = all[k];
      const above = all.slice(k + 1);
      const hit = (x: number, y: number) => above.some((o) => x >= o.rect.x && x <= o.rect.x + o.rect.w && y >= o.rect.y && y <= o.rect.y + o.rect.h);
      let pt = { x: sh.rect.x + sh.rect.w / 2, y: sh.rect.y + sh.rect.h / 2 };
      search: for (const fy of [0.5, 0.85, 0.15]) {
        for (const fx of [0.5, 0.85, 0.15]) {
          const q = { x: sh.rect.x + sh.rect.w * fx, y: sh.rect.y + sh.rect.h * fy };
          if (!hit(q.x, q.y)) {
            pt = q;
            break search;
          }
        }
      }
      const c = await client(pt.x, pt.y);
      pointer("pointerdown", c.x, c.y, main());
      pointer("pointerup", c.x, c.y, window);
      await waitFor(() => inView("slide-xfrm-box"), `the selection box on "${name}"`, 5000);
      return sh;
    }
    async function dragEl(el: Element, dxPt: number, dyPt: number) {
      const r = el.getBoundingClientRect();
      const { k } = await client(0, 0);
      const from = { x: r.left + r.width / 2, y: r.top + r.height / 2 };
      const [dx, dy] = [dxPt * k, dyPt * k];
      pointer("pointerdown", from.x, from.y, el);
      pointer("mousedown", from.x, from.y, el);
      for (let i = 1; i <= 6; i++) {
        pointer("pointermove", from.x + (dx * i) / 6, from.y + (dy * i) / 6, window);
        await frames(1);
      }
      pointer("pointerup", from.x + dx, from.y + dy, window);
      pointer("mouseup", from.x + dx, from.y + dy, el);
      await frames(2);
    }
    const openInsert = async () => {
      click(await testId("slides-insert", viewer()!, 5000));
      await testId("slides-insert-menu", viewer()!, 5000);
    };
    /** Right-clicks the cell reading `text` of the table on slide 4 and picks Bảng → `item`. */
    async function tableMenu(text: string, item: string) {
      const line = await lineOf(T.table, (l) => !!l.cell && l.text.trim() === text);
      const p = await client(line.rect.x + Math.min(line.rect.w / 2, 20), line.rect.y + line.rect.h / 2);
      main().dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 2, buttons: 2 }));
      const group = await waitFor(() => document.querySelector<HTMLElement>('[data-item-id="shape-table"]'), "the Bảng submenu", 5000);
      const sel = `[data-item-id="shape-table-${item}"]`;
      group.dispatchEvent(new PointerEvent("pointerenter", { bubbles: true, pointerType: "mouse" }));
      await frames(2);
      if (!document.querySelector(sel)) click(group);
      click(await waitFor(() => document.querySelector<HTMLElement>(sel), `Bảng → ${item}`, 5000));
    }
    /** The table of slide 4 from the XML: cell texts row by row, grid columns, frame and widths. */
    async function grid() {
      const xml = await xmlOf(T.table);
      const cells = Array.from(xml.matchAll(/<a:tr\b[^>]*>([\s\S]*?)<\/a:tr>/g)).map((r) =>
        Array.from(r[1].matchAll(/<a:tc\b[^>]*?(?:\/>|>([\s\S]*?)<\/a:tc>)/g)).map((c) => Array.from((c[1] ?? "").matchAll(/<a:t>([^<]*)<\/a:t>/g)).map((t) => t[1]).join("")),
      );
      const widths = Array.from(xml.matchAll(/<a:gridCol w="(\d+)"/g)).map((m) => Number(m[1]));
      const heights = Array.from(xml.matchAll(/<a:tr\b[^>]*\bh="(\d+)"/g)).map((m) => Number(m[1]));
      const f = /<p:graphicFrame>[\s\S]*?<a:off x="(\d+)" y="\d+"\/><a:ext cx="(\d+)" cy="(\d+)"\/>/.exec(xml);
      const sum = (a: number[]) => a.reduce((x, y) => x + y, 0);
      const frame = f ? { x: Number(f[1]), cx: Number(f[2]), cy: Number(f[3]) } : null;
      const sized = !!frame && frame.cx === sum(widths) && frame.cy === sum(heights);
      return { cells, cols: widths.length, frame, sized };
    }
    const rowOf = (g: { cells: string[][] }, first: string) => g.cells.find((r) => r[0] === first) ?? [];
    const count = async (title: string, element: string) => (await layout()).slides[await indexOf(title)].shapes.filter((x) => x.element === element).length;

    /** A step whose failure is annotated from `KNOWN`; it leaves typing first. */
    const step: Step = (id, short, text, body) =>
      h.step(id, short, text, async (s) => {
        let thrown = false;
        try {
          await leaveTyping();
          await body(s);
        } catch (e) {
          thrown = true;
          throw e;
        } finally {
          if (KNOWN[id] && (thrown || s.checks.some((c) => !c.ok))) s.note(`known gap: ${KNOWN[id]}`);
        }
      });

    const opened = await step("pdr-1", "Open the company deck", "Open AnPhat-Q4.pptx: 7 slides in the strip; the crate reads the titles in order, a table on slide 4, a chart on slide 5, a picture, a shape and a group on slide 6, and notes on slides 1, 3 and 6.", async (s) => {
      const p = await projectWith(h, "Deck round trip QA", [["deck-roundtrip-pptx", FILE], ["pic-png", PNG]]);
      abs = p.abs(FILE);
      pid = p.project.id;
      await openFromTree(FILE);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(n, 20_000);
      current = await fileBytes(abs);
      const l = await layout();
      s.check(JSON.stringify(l.slides.map((x) => x.title.trim())) === JSON.stringify(START), `titles: ${l.slides.map((x) => x.title).join(" | ")}`);
      const el = (i: number) => l.slides[i].shapes.map((x) => x.element).join(",");
      s.check(el(3).includes("table"), `slide 4 shapes: ${el(3)}`);
      s.check(el(4).includes("chart"), `slide 5 shapes: ${el(4)}`);
      s.check(el(5).includes("picture") && el(5).includes("group") && l.slides[5].shapes.some((x) => x.name === BOX), `slide 6 shapes: ${el(5)}`);
      s.check([0, 2, 5].every((i) => l.slides[i].notes.trim().length > 0) && !l.slides[1].notes.trim(), "notes on slides 1, 3 and 6 only");
      await verify(s, "open");
      await s.shot();
    });
    if (!opened) {
      for (let i = 2; i <= 18; i++) h.skip(`pdr-${i}`, "skipped", "", "skipped: the deck did not open");
      return;
    }

    await step("pdr-2", "Type at the end of a bullet", `On slide 3 double-click "Doanh thu tăng 22%", put the caret at the end and type "${TYPED}"; Esc. The paragraph in the file reads "Doanh thu tăng 22%${TYPED}" and keeps its level.`, async (s) => {
      await toSlide(T.bullets);
      const ta = await typeOn(await lineOf(T.bullets, (l) => l.text.startsWith("Doanh thu tăng")));
      select(ta, ta.value.length, ta.value.length);
      typeText(ta, TYPED);
      await sleep(600);
      await leaveTyping();
      const xml = await until(T.bullets, (x) => paragraphs(x).some((q) => q.text === `Doanh thu tăng 22%${TYPED}`), "the typed text");
      const par = paragraphs(xml).find((q) => q.text.startsWith("Doanh thu tăng"));
      s.check(par?.text === `Doanh thu tăng 22%${TYPED}`, `the paragraph reads "${par?.text}"`);
      s.check(!!par && !/lvl="[1-9]"/.test(par.ppr), "it stays at level 1");
      await verify(s, "typing");
      await s.shot();
    });

    await step("pdr-3", "Tab demotes a bullet", 'Double-click "Chi phí giảm 5%" (level 1), put the caret at the start and press Tab: the paragraph gets lvl="1" in the file.', async (s) => {
      const ta = await typeOn(await lineOf(T.bullets, (l) => l.text.startsWith("Chi phí")));
      select(ta, 0, 0);
      press("Tab", {}, ta);
      await sleep(400);
      await leaveTyping();
      const xml = await until(T.bullets, (x) => !!paragraphs(x).find((q) => q.text.startsWith("Chi phí"))?.ppr.includes('lvl="1"'), "the level");
      const par = paragraphs(xml).find((q) => q.text.startsWith("Chi phí"));
      s.check(!!par?.ppr.includes('lvl="1"'), `pPr ${par?.ppr || "(none)"}`);
      await verify(s, "Tab");
    });

    let swatch = "";
    // The template title is bold by inheritance, so ⌘B turns it off (b="0"), as in PowerPoint; the bar says which.
    let boldAttr = 'b="1"';
    await step("pdr-4", "Format the title: bold, 40 pt, colour, centre", "Double-click the title of slide 3, select it all and press ⌘B, type 40 in the size box, pick a colour (not white or black) and press centre: the title's bold flips (the template title is bold, so b=0), sz=4000, has that colour and the paragraph algn=ctr.", async (s) => {
      const ta = await typeOn(await lineOf(T.bullets, (l) => l.text.trim() === T.bullets));
      select(ta, 0, ta.value.length);
      await sleep(200);
      await waitFor(() => control("bold"), "the format bar", 5000);
      boldAttr = control("bold")?.getAttribute("aria-pressed") === "true" ? 'b="0"' : 'b="1"';
      press("b", { meta: true }, ta);
      await until(T.bullets, (x) => paragraphs(x).some((q) => q.text === T.bullets && q.runs.every((r) => r.rpr.includes(boldAttr))), "bold");
      const box = control("size") as HTMLInputElement | null;
      if (box) {
        box.focus();
        box.value = "40";
        box.dispatchEvent(new Event("input", { bubbles: true }));
        box.dispatchEvent(new Event("change", { bubbles: true }));
        await until(T.bullets, (x) => paragraphs(x).some((q) => q.text === T.bullets && q.runs.every((r) => r.rpr.includes('sz="4000"'))), "the size");
      }
      await clickBar("fontColor");
      const sw = await waitFor(() => Array.from(document.querySelectorAll<HTMLElement>('[data-testid^="fb-color-"]')).find((e) => !/^fb-color-(none|ffffff|000000)$/i.test(e.dataset.testid ?? "")), "a palette swatch", 5000);
      swatch = (sw.dataset.testid ?? "").replace("fb-color-", "").toUpperCase();
      pointer("mousedown", 0, 0, sw);
      sw.click();
      await until(T.bullets, (x) => x.toUpperCase().includes(`VAL="${swatch}"`), "the colour");
      await clickBar("align:center");
      const xml = await until(T.bullets, (x) => !!paragraphs(x).find((q) => q.text === T.bullets)?.ppr.includes('algn="ctr"'), "the alignment");
      await leaveTyping();
      const t = paragraphs(xml).find((q) => q.text === T.bullets);
      s.check(!!t && t.runs.every((r) => r.rpr.includes(boldAttr)), `bold flipped to ${boldAttr} (${t?.runs.map((r) => r.rpr).join(" ")})`);
      s.check(!!box && !!t && t.runs.every((r) => r.rpr.includes('sz="4000"')), "40 pt");
      s.check(!!t && t.runs.every((r) => r.rpr.toUpperCase().includes(`<A:SRGBCLR VAL="${swatch}"`)), `colour #${swatch}`);
      s.check(!!t?.ppr.includes('algn="ctr"'), `centred (${t?.ppr || "no pPr"})`);
      await verify(s, "format");
      await s.shot();
    });

    await step("pdr-5", "Chèn → Ảnh… on the last slide", "Go to slide 7 and choose Chèn → Ảnh… → new.png: one picture more on that slide, in one write.", async (s) => {
      await toSlide(T.plan);
      const was = await count(T.plan, "picture");
      await openInsert();
      await hostCan("pickPicture")(PNG, async () => click(await testId("slides-insert-picture", viewer()!, 5000)));
      current = await written(abs, current, n, "the picture");
      s.check((await count(T.plan, "picture")) === was + 1, "one picture more on slide 7");
      await verify(s, "insert picture");
    });

    await step("pdr-6", "Chèn → Bảng 3 × 4", "Open Chèn and click the 3 × 4 cell of the table grid: a 3-row, 4-column table is on slide 7.", async (s) => {
      await openInsert();
      const cell = await testId("slides-insert-table-3x4", viewer()!, 5000);
      cell.dispatchEvent(new PointerEvent("pointerenter", { bubbles: true, pointerType: "mouse" }));
      await frames(2);
      click(cell);
      current = await written(abs, current, n, "the table");
      s.check((await count(T.plan, "table")) === 1, "one table on slide 7");
      const xml = await xmlOf(T.plan);
      s.check((xml.match(/<a:tr[ >]/g) ?? []).length === 3 && (xml.match(/<a:gridCol /g) ?? []).length === 4, "3 rows and 4 columns in the file");
      await verify(s, "insert table");
    });

    await step("pdr-7", "Chèn → Biểu đồ cột", "Open Chèn and choose the column chart: a chart with its own chart part is on slide 7.", async (s) => {
      await openInsert();
      click(await testId("slides-insert-chart-column", viewer()!, 5000));
      current = await written(abs, current, n, "the chart");
      s.check((await count(T.plan, "chart")) === 1, "one chart on slide 7");
      s.check((await zipNames(abs)).filter((x) => /^ppt\/charts\/chart\d+\.xml$/.test(x)).length === 2, "the deck has two chart parts");
      await verify(s, "insert chart");
    });

    await step("pdr-8", "Edit a table cell", 'On slide 4 double-click the cell "5,2" (Miền Bắc, Q3), select it all and type "5,4"; Esc: the cell reads 5,4 in the file and in the crate\'s text.', async (s) => {
      await toSlide(T.table);
      const ta = await typeOn(await lineOf(T.table, (l) => !!l.cell && l.text.trim() === "5,2"));
      select(ta, 0, ta.value.length);
      typeText(ta, "5,4");
      await sleep(600);
      await leaveTyping();
      const xml = await until(T.table, (x) => x.includes("<a:t>5,4</a:t>"), "the cell");
      s.check(xml.includes("<a:t>5,4</a:t>") && !xml.includes("<a:t>5,2</a:t>"), "the cell reads 5,4 in the slide XML");
      const i = await indexOf(T.table);
      s.check((await layout()).texts.some((t) => t.slide === i && !!t.cell && t.text.trim() === "5,4"), "the crate reads 5,4 in a cell");
      await verify(s, "table cell");
    });

    await step("pdr-19", "Bảng → Chèn hàng phía dưới", 'On slide 4 right-click the cell "Miền Trung" and choose Bảng → Chèn hàng phía dưới: 5 rows in the file, an empty row of 4 cells right below "Miền Trung", and the frame as tall as its rows.', async (s) => {
      await toSlide(T.table);
      await tableMenu("Miền Trung", "row-below");
      current = await written(abs, current, n, "the new row");
      const g = await grid();
      s.check(g.cells.length === 5, `5 rows (got ${g.cells.length})`);
      s.check(g.cells[3]?.length === 4 && g.cells[3].every((c) => c === "") && g.cells[2]?.[0] === "Miền Trung" && g.cells[4]?.[0] === "Miền Nam", `the empty row is below "Miền Trung": ${JSON.stringify(g.cells.map((r) => r[0]))}`);
      s.check(g.sized, `the frame is the sum of the rows and columns: ${JSON.stringify(g.frame)}`);
      await verify(s, "insert row below");
    });

    await step("pdr-20", "Bảng → Chèn hàng phía trên, then ⌘Z", 'Right-click "Vùng" and choose Bảng → Chèn hàng phía trên: 6 rows, the empty one first; ⌘Z takes it back out (5 rows, "Vùng" first).', async (s) => {
      await tableMenu("Vùng", "row-above");
      current = await written(abs, current, n, "the row above");
      let g = await grid();
      s.check(g.cells.length === 6 && g.cells[0].every((c) => c === "") && g.cells[1]?.[0] === "Vùng", `the empty row is first: ${JSON.stringify(g.cells.map((r) => r[0]))}`);
      viewKey("z", { meta: true });
      current = await written(abs, current, n, "the undo");
      g = await grid();
      s.check(g.cells.length === 5 && g.cells[0][0] === "Vùng", `after ⌘Z: ${g.cells.length} rows, first "${g.cells[0]?.[0]}"`);
      await verify(s, "insert row above + undo");
    });

    await step("pdr-21", "Bảng → Chèn cột bên phải / bên trái", 'Right-click "Q4" → Chèn cột bên phải, then "Q3" → Chèn cột bên trái: 6 grid columns, every row 6 cells, the header row reads Vùng, -, Q3, Q4, -, Tăng; the table is as wide as its columns and stays on the slide.', async (s) => {
      await tableMenu("Q4", "col-right");
      current = await written(abs, current, n, "the column on the right");
      await tableMenu("Q3", "col-left");
      current = await written(abs, current, n, "the column on the left");
      const g = await grid();
      s.check(g.cols === 6 && g.cells.every((r) => r.length === 6), `6 columns in the grid and in every row (grid ${g.cols}, rows ${g.cells.map((r) => r.length).join(",")})`);
      s.check(JSON.stringify(g.cells[0]) === JSON.stringify(["Vùng", "", "Q3", "Q4", "", "Tăng"]), `header row: ${JSON.stringify(g.cells[0])}`);
      const pres = (await zipPart(abs, "ppt/presentation.xml")) ?? "";
      const slideW = Number(/<p:sldSz cx="(\d+)"/.exec(pres)?.[1] ?? 0);
      s.check(g.sized && !!g.frame && g.frame.x + g.frame.cx <= slideW, `the table fits the slide: ${JSON.stringify(g.frame)}, slide ${slideW}`);
      await verify(s, "insert columns");
    });

    await step("pdr-22", "Bảng → Xoá hàng / Xoá cột", 'Right-click "Miền Trung" → Xoá hàng, then "Tăng" → Xoá cột: 4 rows and 5 columns; "Miền Trung", "Tăng" and "31%" are gone; the edited cell 5,4 stays.', async (s) => {
      await tableMenu("Miền Trung", "delete-row");
      current = await written(abs, current, n, "the row deletion");
      await tableMenu("Tăng", "delete-col");
      current = await written(abs, current, n, "the column deletion");
      const g = await grid();
      s.check(g.cells.length === 4 && g.cols === 5 && g.cells.every((r) => r.length === 5), `4 × 5 (got ${g.cells.length} × ${g.cols})`);
      const flat = g.cells.flat();
      s.check(!flat.includes("Miền Trung") && !flat.includes("Tăng") && !flat.includes("31%"), "the deleted row and column are gone");
      s.check(JSON.stringify(rowOf(g, "Miền Bắc")) === JSON.stringify(["Miền Bắc", "", "5,4", "6,8", ""]), `row "Miền Bắc": ${JSON.stringify(rowOf(g, "Miền Bắc"))}`);
      s.check(g.sized, `the frame is the sum of the rows and columns: ${JSON.stringify(g.frame)}`);
      await verify(s, "delete row and column");
    });

    await step("pdr-23", "The caret crosses paragraphs", 'On slide 3 double-click "Miền Bắc dẫn đầu", put the caret at its end and press →: the caret is at the start of "Miền Nam ổn định"; type "Và "; ↓ goes into "Chi phí giảm 5%", ↑ back into "Và Miền Nam ổn định", ← at its start into "Miền Bắc dẫn đầu". The file has "Và Miền Nam ổn định".', async (s) => {
      await toSlide(T.bullets);
      const ta = await typeOn(await lineOf(T.bullets, (l) => l.text.trim() === "Miền Bắc dẫn đầu"));
      select(ta, ta.value.length, ta.value.length);
      press("ArrowRight", {}, ta);
      await waitFor(() => input()?.value === "Miền Nam ổn định" || null, "→ into the next paragraph", 6000).catch(() => undefined);
      s.check(input()?.value === "Miền Nam ổn định" && input()?.selectionStart === 0, `→ at the end: editing "${input()?.value}" at ${input()?.selectionStart}`);
      typeText(input()!, "Và ");
      press("ArrowDown", {}, input()!);
      await waitFor(() => input()?.value.startsWith("Chi phí") || null, "↓ into the next paragraph", 8000).catch(() => undefined);
      s.check(!!input()?.value.startsWith("Chi phí"), `↓ on the last line: editing "${input()?.value}"`);
      press("ArrowUp", {}, input()!);
      await waitFor(() => input()?.value === "Và Miền Nam ổn định" || null, "↑ into the paragraph before", 8000).catch(() => undefined);
      s.check(input()?.value === "Và Miền Nam ổn định", `↑ on the first line: editing "${input()?.value}"`);
      select(input()!, 0, 0);
      press("ArrowLeft", {}, input()!);
      await waitFor(() => input()?.value === "Miền Bắc dẫn đầu" || null, "← into the paragraph before", 6000).catch(() => undefined);
      s.check(input()?.value === "Miền Bắc dẫn đầu", `← at the start: editing "${input()?.value}"`);
      await leaveTyping();
      const xml = await until(T.bullets, (x) => paragraphs(x).some((q) => q.text === "Và Miền Nam ổn định"), "the typed text");
      const b = paragraphs(xml);
      s.check(b.some((q) => q.text === "Và Miền Nam ổn định") && b.some((q) => q.text === "Miền Bắc dẫn đầu"), "the file has \"Và Miền Nam ổn định\" and the paragraphs around it unchanged");
      await verify(s, "caret across paragraphs");
    });

    await step("pdr-24", "Enter and F2 edit a selected shape", `On slide 6 click "${BOX}" and press Enter: its text is in edit mode; Esc; click it again and press F2: edit mode again.`, async (s) => {
      await toSlide(T.team);
      for (const k of ["Enter", "F2"]) {
        await pickShape(BOX);
        viewKey(k);
        const ta = await waitFor(() => (input()?.value ? input() : null), `edit mode after ${k}`, 5000).catch(() => input());
        s.check(!!ta && ta.value.trim().length > 0, `${k} on the selected shape: editing "${ta?.value ?? ""}"`);
        await leaveTyping();
      }
    });

    await step("pdr-9", "⌘[ sends the note box behind the picture", `On slide 6 click "${BOX}" (it overlaps the picture) and press ⌘[: in the file the box now comes before the picture in the shape tree.`, async (s) => {
      await toSlide(T.team);
      await pickShape(BOX);
      viewKey("[", { meta: true });
      const order = (x: string) => [x.indexOf(`name="${BOX}"`), x.indexOf(`name="${PIC}"`)];
      const xml = await until(T.team, (x) => order(x)[0] < order(x)[1], "the z-order");
      const [b, p] = order(xml);
      s.check(b >= 0 && p >= 0 && b < p, `box at ${b}, picture at ${p}`);
      await verify(s, "z-order");
    });

    await step("pdr-10", "Move and resize the note box", `Select "${BOX}", drag it ${MOVE.dx} pt right and ${MOVE.dy} pt down, then drag its bottom-right handle ${GROW.dx} pt right and ${GROW.dy} pt down: its xfrm in the file moved and grew by those amounts (±2 pt).`, async (s) => {
      await pickShape(BOX);
      await dragEl(inView("slide-xfrm-box")!, MOVE.dx, MOVE.dy);
      await until(T.team, (x) => xfrmOf(x, BOX)?.x !== BOX_XFRM.x, "the move");
      await waitFor(() => inView("slide-xfrm-handle-se"), "the resize handle", 5000);
      await dragEl(inView("slide-xfrm-handle-se")!, GROW.dx, GROW.dy);
      const xml = await until(T.team, (x) => xfrmOf(x, BOX)?.cx !== BOX_XFRM.cx, "the resize");
      const f = xfrmOf(xml, BOX);
      const want = { x: BOX_XFRM.x + MOVE.dx * EMU, y: BOX_XFRM.y + MOVE.dy * EMU, cx: BOX_XFRM.cx + GROW.dx * EMU, cy: BOX_XFRM.cy + GROW.dy * EMU };
      s.check(!!f && near(f.x, want.x) && near(f.y, want.y), `offset ${f?.x},${f?.y} (want ${want.x},${want.y})`);
      s.check(!!f && near(f.cx, want.cx) && near(f.cy, want.cy), `size ${f?.cx}x${f?.cy} (want ${want.cx}x${want.cy})`);
      await verify(s, "move/resize");
      await s.shot();
    });

    await step("pdr-11", "Edit speaker notes", `On slide 3 replace the notes with "${NOTES}" in the notes pane: the crate reads the new notes for slide 3.`, async (s) => {
      await toSlide(T.bullets);
      const box = (await waitFor(() => inView("slides-notes-input"), "the notes pane", 8000)) as HTMLTextAreaElement;
      box.focus();
      box.value = NOTES;
      box.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: "." }));
      current = await written(abs, current, n, "the notes");
      box.blur();
      const l = await layout();
      s.check(l.slides[await indexOf(T.bullets)].notes.trim() === NOTES, `notes: "${l.slides[await indexOf(T.bullets)].notes.trim()}"`);
      await verify(s, "notes");
    });

    await step("pdr-12", "⌘D duplicates slide 3", "Click thumbnail 3 and press ⌘D: 8 slides, the copy right after the original with the same title, text and notes.", async (s) => {
      await pickThumb(await indexOf(T.bullets));
      await stripKey("d", { meta: true });
      n = 8;
      current = await written(abs, current, n, "the duplicate");
      const l = await layout();
      const t = l.slides.map((x) => x.title.trim());
      s.check(t[2] === T.bullets && t[3] === T.bullets, `titles: ${t.join(" | ")}`);
      s.check(l.slides[3].notes.trim() === NOTES, "the copy has the notes");
      await verify(s, "duplicate");
    });

    await step("pdr-13", "⌥↑ moves the last slide up", 'Click the last thumbnail ("Kế hoạch 2027") and press ⌥↑: it is now the 7th slide, before "Đội ngũ".', async (s) => {
      await pickThumb(n - 1);
      await stripKey("ArrowUp", { alt: true });
      current = await written(abs, current, n, "the move");
      const t = await titles();
      s.check(t[6] === T.plan && t[7] === T.team, `titles: ${t.join(" | ")}`);
      await verify(s, "reorder");
    });

    await step("pdr-14", "Delete removes the copy", "Click thumbnail 4 (the copy of slide 3) and press Delete: 7 slides again, in the order expected.", async (s) => {
      await pickThumb(3);
      await stripKey("Delete");
      n = 7;
      current = await written(abs, current, n, "the delete");
      const t = await titles();
      s.check(JSON.stringify(t) === JSON.stringify(END), `titles: ${t.join(" | ")}`);
      await verify(s, "delete");
    });

    await step("pdr-15", "⌘Z brings the copy back, ⌘⇧Z deletes it again", "⌘Z: 8 slides with the copy at 4; ⌘⇧Z: 7 slides in the expected order.", async (s) => {
      await stripKey("z", { meta: true });
      n = 8;
      current = await written(abs, current, n, "the undo");
      const t1 = await titles();
      s.check(t1.length === 8 && t1[3] === T.bullets, `after ⌘Z: ${t1.join(" | ")}`);
      await stripKey("z", { meta: true, shift: true });
      n = 7;
      current = await written(abs, current, n, "the redo");
      const t2 = await titles();
      s.check(JSON.stringify(t2) === JSON.stringify(END), `after ⌘⇧Z: ${t2.join(" | ")}`);
      await verify(s, "undo/redo");
    });

    await step("pdr-16", "Close, reopen, and every edit is in the file", "Close the tab and open the deck again: 7 slides; the crate and the XML show every step's effect (typed text, level, title format, inserted picture/table/chart, cell, z-order, xfrm, notes, slide order).", async (s) => {
      await closeFile(FILE);
      await openFromTree(FILE);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(7, 20_000);
      const l = await layout();
      const t = l.slides.map((x) => x.title.trim());
      s.check(JSON.stringify(t) === JSON.stringify(END), `slide order: ${t.join(" | ")}`);
      const b = paragraphs(await xmlOf(T.bullets));
      s.check(b.some((q) => q.text === `Doanh thu tăng 22%${TYPED}`), "the typed text (pdr-2)");
      s.check(!!b.find((q) => q.text.startsWith("Chi phí"))?.ppr.includes('lvl="1"'), "the Tab level (pdr-3)");
      const title = b.find((q) => q.text === T.bullets);
      s.check(!!title && title.runs.every((r) => r.rpr.includes(boldAttr) && r.rpr.includes('sz="4000"')) && title.ppr.includes('algn="ctr"') && (!swatch || title.runs.every((r) => r.rpr.toUpperCase().includes(swatch))), "the title format (pdr-4)");
      const plan = l.slides[await indexOf(T.plan)].shapes.map((x) => x.element);
      s.check(plan.includes("picture") && plan.includes("table") && plan.includes("chart"), `slide "${T.plan}" objects: ${plan.join(",")} (pdr-5..7)`);
      s.check((await xmlOf(T.table)).includes("<a:t>5,4</a:t>"), "the cell (pdr-8)");
      const g = await grid();
      s.check(g.cells.length === 4 && g.cols === 5 && g.sized, `the table is 4 × 5 (pdr-19..22): ${g.cells.length} × ${g.cols}`);
      s.check(b.some((q) => q.text === "Và Miền Nam ổn định"), "the text typed after crossing (pdr-23)");
      const team = await xmlOf(T.team);
      s.check(team.indexOf(`name="${BOX}"`) < team.indexOf(`name="${PIC}"`), "the z-order (pdr-9)");
      const f = xfrmOf(team, BOX);
      s.check(!!f && near(f.x, BOX_XFRM.x + MOVE.dx * EMU) && near(f.cx, BOX_XFRM.cx + GROW.dx * EMU), `the xfrm (pdr-10): ${JSON.stringify(f)}`);
      s.check(l.slides[await indexOf(T.bullets)].notes.trim() === NOTES, "the notes (pdr-11)");
      s.check(l.slides[await indexOf(T.team)].shapes.some((x) => x.element === "group"), "the group survives");
      s.check(l.slides[await indexOf(T.chart)].shapes.some((x) => x.element === "chart"), "the original chart survives");
      await verify(s, "reopen");
      await s.shot();
    });

    await step("pdr-17", "Strict package structure", "Every internal relationship target exists; every part has a content type; slide ids are unique; shape ids are unique on every slide; no shape has a negative size.", async (s) => {
      const names = new Set(await zipNames(abs));
      const ct = (await zipPart(abs, "[Content_Types].xml")) ?? "";
      const defaults = new Set(Array.from(ct.matchAll(/<Default Extension="([^"]+)"/g)).map((m) => m[1].toLowerCase()));
      const overrides = new Set(Array.from(ct.matchAll(/<Override PartName="\/([^"]+)"/g)).map((m) => m[1]));
      const problems: string[] = [];
      for (const name of names) {
        if (name.endsWith("/")) continue;
        const ext = name.slice(name.lastIndexOf(".") + 1).toLowerCase();
        if (name !== "[Content_Types].xml" && !overrides.has(name) && !defaults.has(ext)) problems.push(`no content type: ${name}`);
        if (!name.endsWith(".rels")) continue;
        const source = name === "_rels/.rels" ? "" : name.replace(/_rels\/([^/]+)\.rels$/, "$1");
        for (const m of ((await zipPart(abs, name)) ?? "").matchAll(/<Relationship\b[^>]*>/g)) {
          if (/TargetMode="External"/.test(m[0])) continue;
          const target = /Target="([^"]+)"/.exec(m[0])?.[1] ?? "";
          if (!names.has(resolve(source, target))) problems.push(`${name}: missing ${target}`);
        }
      }
      for (const o of overrides) if (!names.has(o)) problems.push(`content type for a missing part: ${o}`);
      const pres = (await zipPart(abs, "ppt/presentation.xml")) ?? "";
      const ids = Array.from(pres.matchAll(/<p:sldId id="(\d+)"/g)).map((m) => m[1]);
      if (new Set(ids).size !== ids.length) problems.push(`duplicate slide ids ${ids.join(",")}`);
      for (const sl of await fileSlides(abs)) {
        const xml = (await zipPart(abs, sl.part)) ?? "";
        const sids = Array.from(xml.matchAll(/<p:cNvPr id="(\d+)"/g)).map((m) => m[1]);
        if (new Set(sids).size !== sids.length) problems.push(`${sl.part}: duplicate shape ids ${sids.join(",")}`);
        if (/<a:ext cx="-|cy="-/.test(xml)) problems.push(`${sl.part}: negative size`);
      }
      s.check(!problems.length, problems.length ? problems.slice(0, 12).join(" | ") : `${names.size} parts, all consistent`);
      s.must(verified > 0, `the verifier ran ${verified} times`);
      s.check(!verdicts.length, verdicts.length ? `verifier problems: ${verdicts.join(" | ")}` : "the verifier passed after every write");
    });

    await reader?.(h, { abs, step });
  },
});

export default deckRoundtrip();
