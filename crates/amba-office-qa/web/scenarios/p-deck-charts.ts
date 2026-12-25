/**
 * A stock chart and a SmartArt on slides, through the real UI: the synthetic deck
 * (`qa_fixture` "deck-charts-pptx") is opened in the
 * slide view and the canvas a person sees is probed. The stock chart draws natively (green up
 * bars, red down bars, dark high-low lines; no "Chart: …" stand-in); the SmartArt draws its
 * stored drawing (blue boxes with their text; no stand-in), and selecting it or double-clicking
 * its text shows the "shown as a picture" note and opens no text editing. An edit elsewhere on
 * the slide saves the file; the chart and SmartArt parts stay byte for byte, and after closing
 * and reopening both draw again.
 * Three more slides are drawn natively too: a surface chart as a filled contour map (gold,
 * orange, purple and turquoise bands with a legend of their ranges), a pie combined with a
 * column series on axes (the pie over the plot, the columns on their axes), and a SmartArt
 * inside `mc:AlternateContent` that draws its drawing (green boxes, captions in their own
 * `dsp:txXfrm` rectangles below them) rather than its red fallback.
 */
import { frames, press, sleep, testId, waitFor } from "../dom";
import { closeFile, fileBytes, openFromTree, projectWith, zipPart } from "../files";
import type { Harness } from "../harness";
import { hostCan } from "../host";
import { inView, pickThumb, stripShows, texts, viewer, written } from "../slides";
import type { Scenario } from "../scenario";

const FILE = "desk/GiaVaQuyTrinh.pptx";
const SLIDES = 5;
const STEPS = ["Lập kế hoạch", "Triển khai", "Đánh giá"];
const CAPTIONS = ["Ý tưởng", "Thiết kế", "Ra mắt"];
const PARTS = ["ppt/charts/chart1.xml", "ppt/diagrams/data1.xml", "ppt/diagrams/drawing1.xml", "ppt/diagrams/layout1.xml"];

interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}
interface Layout {
  width: number;
  slides: Array<{ shapes: Array<{ id: string; name: string; rect: Rect; element?: string }> }>;
  texts: Array<{ slide: number; text: string; rect: Rect }>;
}

function pointer(type: string, x: number, y: number, target: EventTarget) {
  const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") ? 1 : 0, pointerId: 1, pointerType: "mouse", isPrimary: true, detail: type === "dblclick" ? 2 : 1 };
  target.dispatchEvent(new (type.startsWith("pointer") ? PointerEvent : MouseEvent)(type, init));
}

const scenario: Scenario = {
  ref: "p-deck-charts",
  title: "Stock chart and SmartArt on slides",
  async run(h: Harness) {
    let pid = "";
    let abs = "";
    let lay: Layout | null = null;
    const layout = async () => (lay = await (hostCan("slideLayout")({ projectId: pid, path: FILE }, "vi") as Promise<Layout>));
    const root = () => viewer()!;
    const main = () => root().querySelector<HTMLElement>('[data-testid="slides-main"]')!;
    const canvas = () => main().querySelector<HTMLCanvasElement>("canvas.slide-canvas-el");
    const onSlide = (n: number) => texts("slides_slide_of", { slide: n, total: SLIDES }).includes(root().querySelector('[data-testid="slides-indicator"]')?.textContent?.trim() ?? "");
    const shape = (slide: number, name: string) => {
      const s = lay?.slides[slide].shapes.find((x) => x.name === name);
      if (!s) throw new Error(`no shape "${name}" on slide ${slide + 1}`);
      return s;
    };
    /** Pixels of the canvas inside slide rect `r` (points) that `want` accepts. */
    const count = (r: Rect, want: (p: Uint8ClampedArray, i: number) => boolean) => {
      const c = canvas();
      if (!c || !lay) return 0;
      const k = c.width / lay.width;
      const d = c.getContext("2d")!.getImageData(Math.round(r.x * k), Math.round(r.y * k), Math.max(1, Math.round(r.w * k)), Math.max(1, Math.round(r.h * k))).data;
      let n = 0;
      for (let i = 0; i < d.length; i += 4) if (want(d, i)) n++;
      return n;
    };
    const green = (d: Uint8ClampedArray, i: number) => d[i] < 60 && d[i + 1] > 140 && d[i + 2] > 50 && d[i + 2] < 120;
    const red = (d: Uint8ClampedArray, i: number) => d[i] > 160 && d[i + 1] < 50 && d[i + 2] < 50;
    const blue = (d: Uint8ClampedArray, i: number) => Math.abs(d[i] - 0x1f) < 30 && Math.abs(d[i + 1] - 0x6f) < 30 && Math.abs(d[i + 2] - 0xb4) < 30;
    const standIn = () => (lay?.texts ?? []).some((t) => /^(Biểu đồ|Chart|SmartArt):/.test(t.text.trim()));
    const note = () => inView("slides-smartart-note");
    const settle = async () => {
      await frames(3);
      await sleep(150);
    };
    async function client(x: number, y: number) {
      const r = main().getBoundingClientRect();
      const k = r.width / lay!.width;
      return { x: r.left + x * k, y: r.top + y * k };
    }
    async function clickAtPt(x: number, y: number) {
      const p = await client(x, y);
      pointer("pointerdown", p.x, p.y, main());
      pointer("mousedown", p.x, p.y, main());
      pointer("pointerup", p.x, p.y, window);
      pointer("mouseup", p.x, p.y, main());
      pointer("click", p.x, p.y, main());
    }
    async function goTo(n: number) {
      await pickThumb(n - 1);
      root().focus();
      await waitFor(() => onSlide(n), `slide ${n} on screen`, 5000);
      await settle();
    }
    /** Pixels of `hex` (within 24 per channel) in shape `name` of slide `n`, once painted. */
    async function colourPixels(n: number, name: string, hexes: string[]) {
      await goTo(n);
      const r = shape(n - 1, name).rect;
      const near = (hex: string) => {
        const [R, G, B] = [0, 2, 4].map((k) => parseInt(hex.slice(k, k + 2), 16));
        return (d: Uint8ClampedArray, i: number) => Math.abs(d[i] - R) < 24 && Math.abs(d[i + 1] - G) < 24 && Math.abs(d[i + 2] - B) < 24;
      };
      await waitFor(() => (count(r, near(hexes[0])) > 0 ? true : null), `slide ${n} to paint`, 15_000).catch(() => undefined);
      return hexes.map((h) => count(r, near(h)));
    }
    /** The stock chart's up and down bar pixels on slide 1, once the canvas has painted them. */
    async function stockPixels() {
      await goTo(1);
      const r = shape(0, "Biểu đồ giá").rect;
      await waitFor(() => (count(r, green) > 0 ? true : null), "the stock chart to paint", 15_000).catch(() => undefined);
      return { up: count(r, green), down: count(r, red), dark: count(r, (d, i) => d[i] < 90 && d[i + 1] < 90 && d[i + 2] < 90) };
    }
    async function smartArtPixels() {
      await goTo(2);
      const r = shape(1, "Quy trình").rect;
      await waitFor(() => (count(r, blue) > 0 ? true : null), "the SmartArt to paint", 15_000).catch(() => undefined);
      return count(r, blue) / Math.max(1, count(r, () => true));
    }

    const opened = await h.step("pdc-1", "Open the stock and SmartArt deck", "Open GiaVaQuyTrinh.pptx: 2 slides in the strip, slide 1 (the stock chart) on screen.", async (s) => {
      const p = await projectWith(h, "Stock and SmartArt QA", [["deck-charts-pptx", FILE]]);
      pid = p.project.id;
      abs = p.abs(FILE);
      await openFromTree(FILE);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(SLIDES, 20_000);
      await layout();
      await waitFor(() => canvas() && main().getBoundingClientRect().width > 0, "the slide on screen", 10_000);
      s.check(onSlide(1), "slide 1 is on screen");
      await s.shot();
    });
    if (!opened) {
      for (const id of ["pdc-2", "pdc-3", "pdc-4", "pdc-5", "pdc-6", "pdc-7"]) h.skip(id, "skipped", "", "skipped: the deck did not open");
      return;
    }

    await h.step("pdc-2", "The stock chart draws natively", 'On slide 1 the chart frame shows green up bars (3 days), red down bars (2 days) and dark high-low lines; the layout has no "Biểu đồ: …" stand-in.', async (s) => {
      const px = await stockPixels();
      s.check(px.up > 30 && px.down > 20, `up bars ${px.up} green px, down bars ${px.down} red px`);
      s.check(px.up > px.down, "more up than down (3 up days, 2 down)");
      s.check(px.dark > 20, `high-low lines and labels: ${px.dark} dark px`);
      s.check(!standIn(), "no stand-in text on any slide");
      await s.shot();
    });

    await h.step("pdc-3", "SmartArt: its drawing, and the note when selected", `On slide 2 the SmartArt shows its blue boxes with "${STEPS.join('", "')}"; clicking it selects it and shows the "SmartArt is shown as a picture; edit it in PowerPoint" note under it; a double-click on its text keeps the note and opens no text editing; clicking the empty slide hides the note.`, async (s) => {
      const share = await smartArtPixels();
      s.check(share > 0.2, `blue boxes cover ${(share * 100).toFixed(0)} % of the frame`);
      const words = (lay?.texts ?? []).filter((t) => t.slide === 1).map((t) => t.text.trim());
      s.check(
        STEPS.every((w) => words.includes(w)),
        `the steps' text is laid out: ${words.join(" | ")}`,
      );
      const sa = shape(1, "Quy trình");
      s.check(sa.element === "smartart", `the frame is a SmartArt (${sa.element})`);
      const r = sa.rect;
      await clickAtPt(r.x + r.w / 2, r.y + r.h / 2);
      await waitFor(() => note(), "the SmartArt note", 5000).catch(() => undefined);
      const n = note();
      s.check(!!n && texts("slides_smartart_note").includes(n.textContent?.trim() ?? ""), `the note shows: ${JSON.stringify(n?.textContent?.trim() ?? null)}`);
      const nr = n?.getBoundingClientRect();
      const fr = await client(r.x, r.y + r.h);
      s.check(!!nr && nr.top >= fr.y - 1, "the note sits under the SmartArt");
      await s.shot();
      const line = (lay?.texts ?? []).find((t) => t.slide === 1 && t.text.trim() === STEPS[1])!;
      const p = await client(line.rect.x + line.rect.w / 2, line.rect.y + line.rect.h / 2);
      await sleep(600);
      for (let i = 0; i < 2; i++) {
        pointer("pointerdown", p.x, p.y, main());
        pointer("mousedown", p.x, p.y, main());
        pointer("pointerup", p.x, p.y, window);
        pointer("mouseup", p.x, p.y, main());
        pointer("click", p.x, p.y, main());
      }
      pointer("dblclick", p.x, p.y, main());
      await settle();
      s.check(!!note(), "after a double-click on its text the note is still shown");
      s.check(!inView("slide-typing-input"), "no text editing opens in the SmartArt");
      await clickAtPt(6, lay!.width * 0.5625 - 6);
      await settle();
      s.check(!note(), "clicking the empty slide hides the note");
    });

    await h.step("pdc-4", "Saving and reopening keeps both", "Nudge the title of slide 2 (click it, → once): the file is written. The chart and SmartArt parts (chart1.xml, data1.xml, drawing1.xml, layout1.xml) are byte for byte the same. Close and reopen the deck: the stock chart and the SmartArt draw again.", async (s) => {
      const before = await Promise.all(PARTS.map((p) => zipPart(abs, p)));
      s.check(before.every((x) => !!x), "the four parts are in the file");
      const bytes = await fileBytes(abs);
      await goTo(2);
      const t = shape(1, "Title").rect;
      await clickAtPt(t.x + t.w * 0.9, t.y + t.h / 2);
      await waitFor(() => inView("slide-xfrm-box"), "the selection box on the title", 5000);
      press("ArrowRight", {}, root());
      await written(abs, bytes, SLIDES, "the nudged title");
      const after = await Promise.all(PARTS.map((p) => zipPart(abs, p)));
      const same = PARTS.filter((_, i) => before[i] !== null && before[i] === after[i]);
      s.check(same.length === PARTS.length, `unchanged parts: ${same.length}/${PARTS.length} (${PARTS.filter((p) => !same.includes(p)).join(", ") || "all same"})`);
      await closeFile(FILE);
      await openFromTree(FILE);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(SLIDES, 20_000);
      await layout();
      await waitFor(() => canvas() && main().getBoundingClientRect().width > 0, "the slide on screen", 10_000);
      const px = await stockPixels();
      s.check(px.up > 30 && px.down > 20, `reopened: up bars ${px.up} px, down bars ${px.down} px`);
      const share = await smartArtPixels();
      s.check(share > 0.2 && !standIn(), `reopened: the SmartArt's boxes cover ${(share * 100).toFixed(0)} % of its frame, no stand-in`);
      await s.shot();
    });

    await h.step("pdc-5", "A surface chart draws as a contour map", 'On slide 3 the surface chart "Bề mặt" draws natively: its gold, orange, purple and turquoise bands fill the plot, the legend shows a swatch per band with its range (0-10 … 30-40), and the layout has no "Biểu đồ: …" stand-in.', async (s) => {
      const [gold, orange, purple, turquoise] = await colourPixels(3, "Bề mặt", ["FFD700", "FF8C00", "8B008B", "00CED1"]);
      s.check(gold > 200 && orange > 200 && purple > 200 && turquoise > 50, `band pixels: gold ${gold}, orange ${orange}, purple ${purple}, turquoise ${turquoise}`);
      // The legend (right of the plot) shows one swatch per band; chart text is not in the layout's text list.
      const r = shape(2, "Bề mặt").rect;
      const legend = { x: r.x + r.w * 0.925, y: r.y, w: r.w * 0.075, h: r.h };
      const swatches = ["FFD700", "FF8C00", "8B008B", "00CED1"].map((hex) => {
        const [R, G, B] = [0, 2, 4].map((k) => parseInt(hex.slice(k, k + 2), 16));
        return count(legend, (d, i) => Math.abs(d[i] - R) < 24 && Math.abs(d[i + 1] - G) < 24 && Math.abs(d[i + 2] - B) < 24);
      });
      s.check(swatches.every((n) => n > 0), `legend swatches for the four bands: ${swatches.join(", ")} px`);
      s.check(!standIn(), "no stand-in text on any slide");
      await s.shot();
    });

    await h.step("pdc-6", "A pie with axes draws natively", 'On slide 4 the chart "Tròn và cột" draws its pie (magenta, purple and amber slices) over the plot and its teal columns on their axes; no stand-in.', async (s) => {
      const [magenta, purple, amber, teal] = await colourPixels(4, "Tròn và cột", ["E4007C", "7B1FA2", "FFB300", "0097A7"]);
      s.check(magenta > purple && purple > amber && amber > 50, `slices: magenta ${magenta}, purple ${purple}, amber ${amber} px (50/30/20 %)`);
      s.check(teal > 30, `teal columns: ${teal} px`);
      s.check(!standIn(), "no stand-in text on any slide");
      await s.shot();
    });

    await h.step("pdc-7", "SmartArt in AlternateContent draws its drawing", `On slide 5 the SmartArt "Lộ trình" (inside mc:AlternateContent) draws its green boxes, not its red fallback rectangle; the captions "${CAPTIONS.join('", "')}" sit in their own text rectangles below the boxes (dsp:txXfrm).`, async (s) => {
      const [green, red] = await colourPixels(5, "Lộ trình", ["2E8B57", "E00000"]);
      const r = shape(4, "Lộ trình");
      s.check(green > 500, `green boxes: ${green} px`);
      s.check(red === 0, `no red fallback: ${red} px`);
      s.check(r.element === "smartart", `the frame is a SmartArt (${r.element})`);
      const lines = (lay?.texts ?? []).filter((t) => t.slide === 4 && CAPTIONS.includes(t.text.trim()));
      s.check(lines.length === 3, `captions laid out: ${lines.map((t) => t.text.trim()).join(" | ")}`);
      const below = r.rect.y + r.rect.h * 0.5;
      s.check(lines.every((t) => t.rect.y > below), `captions below the boxes (y > ${below.toFixed(0)} pt): ${lines.map((t) => t.rect.y.toFixed(0)).join(", ")}`);
      s.check(!standIn(), "no stand-in text on any slide");
      await s.shot();
    });
  },
};

export default scenario;
