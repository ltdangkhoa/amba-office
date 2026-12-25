/**
 * Shapes on slides: preset shapes the slide view used to draw as plain boxes (stars,
 * callouts, symbols, arcs, block and curved arrows, solids, flowchart shapes) and outer shadows
 * (the shape's own `a:effectLst`, the theme's effect style through `a:effectRef`, and an empty
 * effect list that turns the theme's shadow off). The synthetic deck (`qa_fixture`
 * "shapes-render-pptx") is opened in the slide view
 * and the canvas a person sees is probed pixel by pixel: inside each shape is its red fill, a
 * point of its box outside the outline is not (so it is not a box); beside each shadowed shape,
 * on the side of its offset, the slide is darker, and on the other side it is not.
 */
import { frames, sleep, testId, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import type { Harness } from "../harness";
import { hostCan } from "../host";
import { stripShows, viewer } from "../slides";
import type { Scenario } from "../scenario";

const FILE = "desk/HinhDang.pptx";

/** Preset, a point inside its outline and a point of its box outside it (fractions of the box). */
const PROBES: Array<[string, [number, number], [number, number]]> = [
  ["star5", [0.5, 0.55], [0.06, 0.06]],
  ["star8", [0.5, 0.5], [0.06, 0.06]],
  ["star12", [0.5, 0.5], [0.04, 0.04]],
  ["star24", [0.5, 0.5], [0.04, 0.04]],
  ["wedgeEllipseCallout", [0.5, 0.5], [0.95, 0.06]],
  ["cloudCallout", [0.5, 0.5], [0.97, 0.04]],
  ["heart", [0.5, 0.5], [0.05, 0.95]],
  ["sun", [0.5, 0.5], [0.06, 0.06]],
  ["moon", [0.15, 0.5], [0.9, 0.1]],
  ["smileyFace", [0.5, 0.5], [0.05, 0.05]],
  ["noSmoking", [0.5, 0.5], [0.05, 0.05]],
  ["donut", [0.5, 0.1], [0.5, 0.5]],
  ["pie", [0.3, 0.7], [0.8, 0.2]],
  ["blockArc", [0.5, 0.1], [0.5, 0.8]],
  ["chord", [0.2, 0.5], [0.85, 0.2]],
  ["quadArrow", [0.5, 0.5], [0.1, 0.1]],
  ["leftRightArrow", [0.5, 0.5], [0.5, 0.08]],
  ["upDownArrow", [0.5, 0.5], [0.08, 0.05]],
  ["curvedRightArrow", [0.08, 0.42], [0.6, 0.45]],
  ["uturnArrow", [0.08, 0.8], [0.3, 0.8]],
  ["can", [0.5, 0.6], [0.03, 0.03]],
  ["cube", [0.4, 0.6], [0.04, 0.04]],
  ["flowChartPunchedTape", [0.5, 0.5], [0.25, 0.05]],
  ["flowChartDocument", [0.5, 0.5], [0.9, 0.96]],
];

interface Shape {
  name: string;
  rect: { x: number; y: number; w: number; h: number };
}
interface Layout {
  width: number;
  slides: Array<{ shapes: Shape[] }>;
  texts: Array<{ slide: number; shape: string; text: string; rect: { x: number; y: number; w: number; h: number } }>;
}

const scenario: Scenario = {
  ref: "p-shapes-render",
  title: "Shapes on slides: preset outlines and shadows",
  async run(h: Harness) {
    let pid = "";
    let lay: Layout | null = null;
    const layout = () => hostCan("slideLayout")({ projectId: pid, path: FILE }, "vi") as Promise<Layout>;
    const canvas = () => viewer()?.querySelector<HTMLCanvasElement>('[data-testid="slides-main"] canvas.slide-canvas-el') ?? null;
    /** RGBA of the slide view's canvas at slide point (x, y) points. */
    const px = (x: number, y: number): [number, number, number, number] => {
      const c = canvas();
      if (!c || !lay) return [0, 0, 0, 0];
      const k = c.width / lay.width;
      const d = c.getContext("2d")!.getImageData(Math.round(x * k), Math.round(y * k), 1, 1).data;
      return [d[0], d[1], d[2], d[3]];
    };
    const red = (p: number[]) => p[0] > 150 && p[1] < 90 && p[2] < 90;
    const lum = (p: number[]) => 0.3 * p[0] + 0.59 * p[1] + 0.11 * p[2];
    const shape = (name: string) => {
      const s = lay?.slides[0].shapes.find((x) => x.name === name);
      if (!s) throw new Error(`no shape "${name}"`);
      return s.rect;
    };
    const at = (name: string, f: [number, number]) => {
      const r = shape(name);
      return px(r.x + r.w * f[0], r.y + r.h * f[1]);
    };

    const opened = await h.step("psr-1", "Open the shapes deck", "Open HinhDang.pptx: one slide in the strip with 24 preset shapes and 3 rectangles; the canvas has drawn the first star.", async (s) => {
      const p = await projectWith(h, "Shapes QA", [["shapes-render-pptx", FILE]]);
      pid = p.project.id;
      await openFromTree(FILE);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(1, 20_000);
      lay = await layout();
      s.check(lay.slides[0].shapes.length === PROBES.length + 3, `${lay.slides[0].shapes.length} shapes on the slide`);
      await waitFor(() => (red(at("Hình star5", [0.5, 0.55])) ? true : null), "the slide canvas to paint", 15_000).catch(() => undefined);
      await frames(2);
      s.check(red(at("Hình star5", [0.5, 0.55])), "the canvas shows the red star");
      await s.shot();
    });
    if (!opened) {
      for (const id of ["psr-2", "psr-3", "psr-4"]) h.skip(id, "skipped", "", "skipped: the deck did not open");
      return;
    }

    await h.step("psr-2", "Presets draw their outline, not a box", `For each of ${PROBES.length} presets (${PROBES.map((p) => p[0]).join(", ")}): the canvas is red inside the outline and not red at a point of the box outside it.`, async (s) => {
      const boxes: string[] = [];
      for (const [prst, inside, outside] of PROBES) {
        const name = `Hình ${prst}`;
        const a = at(name, inside);
        const b = at(name, outside);
        const ok = red(a) && !red(b);
        if (!ok) boxes.push(`${prst} (inside ${a.slice(0, 3).join(",")}, outside ${b.slice(0, 3).join(",")})`);
      }
      s.check(boxes.length === 0, boxes.length ? `drawn wrong: ${boxes.join("; ")}` : `all ${PROBES.length} presets have their outline`);
      await s.shot();
    });

    await h.step("psr-3", "Shadows: own, from the theme, and turned off", 'Beside "Bóng riêng" (own outer shadow, 8 pt at 45°) the slide is darker right of the shape and not left of it; under "Bóng chủ đề" (theme effect style 3, 8 pt down) it is darker below and not above; under "Không bóng" (same theme reference, empty effect list) it is not darker.', async (s) => {
      const bg = lum(px(5, 5));
      const dark = (p: number[]) => bg - lum(p) > 25;
      const own = shape("Bóng riêng");
      const ownRight = px(own.x + own.w + 3, own.y + own.h / 2);
      const ownLeft = px(own.x - 3, own.y + own.h / 2);
      s.check(dark(ownRight) && !dark(ownLeft), `own shadow: right ${lum(ownRight).toFixed(0)}, left ${lum(ownLeft).toFixed(0)}, slide ${bg.toFixed(0)}`);
      const th = shape("Bóng chủ đề");
      const below = px(th.x + th.w / 2, th.y + th.h + 3);
      const above = px(th.x + th.w / 2, th.y - 3);
      s.check(dark(below) && !dark(above), `theme shadow: below ${lum(below).toFixed(0)}, above ${lum(above).toFixed(0)}`);
      const none = shape("Không bóng");
      const under = px(none.x + none.w / 2, none.y + none.h + 3);
      s.check(!dark(under), `empty effect list: below ${lum(under).toFixed(0)}`);
      await s.shot();
    });

    await h.step("psr-4", "Text sits inside the star", 'The text "Sao" of the 5-point star is laid out inside the star\'s inner pentagon: its line starts at least a quarter of the box in from the left edge and is centred within 15 % of the box.', async (s) => {
      await sleep(100);
      const star = shape("Hình star5");
      const line = lay!.texts.find((t) => t.slide === 0 && t.text.trim() === "Sao");
      s.check(!!line, "the star's text is laid out");
      if (line) {
        const mid = line.rect.x + line.rect.w / 2;
        s.check(line.rect.x >= star.x + star.w * 0.25 && line.rect.x + line.rect.w <= star.x + star.w * 0.75, `line ${line.rect.x.toFixed(1)}..${(line.rect.x + line.rect.w).toFixed(1)} in box ${star.x}..${star.x + star.w}`);
        s.check(Math.abs(mid - (star.x + star.w / 2)) < star.w * 0.15, `centred at ${mid.toFixed(1)}`);
      }
    });
  },
};

export default scenario;
