/**
 * The font the letters come from that the font of a text lacks. A page asks for it only when a text needs it, so
 * the first such letters are drawn, and measured, with a font of the system until it is in: once in each start of
 * the app.
 */
import type { StepContext } from "./harness";

export const FALLBACK = "Noto Sans";
/** Vietnamese letters that Caladea, which stands in for Cambria, lacks. */
export const LACKED = /[\u1ea0-\u1ef9]/;

/** The font lists whose first font leaves those letters to the fallback, or is the fallback itself: the layout has it for them. */
const NEEDS = /Caladea|px "?Noto Sans/;

const face = () => [...document.fonts].find((f) => f.family.replace(/["']/g, "") === FALLBACK);
export const fallbackStatus = (): string => face()?.status ?? "not declared";

export function mustBeUnloaded(s: StepContext) {
  s.must(fallbackStatus() === "unloaded", `${FALLBACK} is not loaded yet, or there is nothing to measure (${fallbackStatus()})`);
}

/** Has the dev server keep the font back for so long, so that the page is seen without it. An app whose server does
 * not know the request answers as fast as it can. */
export async function holdFallback(s: StepContext, ms = 1500) {
  const answer = await fetch(`/__qa/slow-fallback-font?ms=${ms}`).then((r) => r.text(), () => "");
  s.note(answer === "held" ? `the dev server keeps ${FALLBACK} back for ${ms} ms` : `${FALLBACK} comes as fast as it can`);
}

/** A run with a lacked letter, as it was drawn on a page before the font was in. */
export interface DrawnRun {
  text: string;
  /** The font the canvas was given. */
  font: string;
  canvas: HTMLCanvasElement;
  /** Its box on the canvas, whole pixels. */
  area: [x: number, y: number, w: number, h: number];
}

/** Looks at each run with a lacked letter as soon as a page canvas has drawn it, before any font can have come in. */
export function watchFallbackRuns(each: (run: DrawnRun, status: string) => void): () => void {
  const proto = CanvasRenderingContext2D.prototype;
  const orig = proto.fillText;
  proto.fillText = function (this: CanvasRenderingContext2D, text: string, x: number, y: number, most?: number) {
    if (most === undefined) orig.call(this, text, x, y);
    else orig.call(this, text, x, y, most);
    if (!LACKED.test(text.normalize("NFC")) || !NEEDS.test(this.font) || !this.canvas.isConnected) return;
    const m = this.getTransform();
    const { width } = this.measureText(text);
    const size = parseFloat(/([\d.]+)px/.exec(this.font)?.[1] ?? "0");
    const [from, to] = [m.transformPoint({ x: x - size * 0.1, y: y - size * 1.1 }), m.transformPoint({ x: x + width * 1.2, y: y + size * 0.35 })];
    const area = [Math.floor(from.x), Math.floor(from.y), Math.ceil(to.x - from.x), Math.ceil(to.y - from.y)] as DrawnRun["area"];
    if (area[2] < 2 || area[3] < 2 || area[0] < 0 || area[1] < 0) return;
    each({ text, font: this.font, canvas: this.canvas as HTMLCanvasElement, area }, fallbackStatus());
  };
  return () => void (proto.fillText = orig);
}
