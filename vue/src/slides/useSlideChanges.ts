/**
 * The object changes of a slide view that goes away (closed with its tab or window, or another file
 * is shown in it): those that wait for a moment are written, the view waits for those on their way,
 * and what the file did not take is kept for the user as typed text is (`useSlideTyping.finish`).
 */
import { onBeforeUnmount, watch } from "vue";
import type { OwedText } from "../document/host";
import type { SlidePort } from "./port";
import type { PptxSlideLayout } from "./types";
import { sameBody } from "./slideTyping";
import type { SlideParagraph } from "./slideText";
import { frameOf, toEmuFrame, type EmuFrame } from "./slideXfrm";
import type { SlideChange, useSlideEdits } from "./useSlideEdits";

/** What the file does not have; `changed`: slides (from 1) with a change that no text says. */
export type OwedChange = OwedText & { changed?: number[] };

const emu = (f: EmuFrame) => [f.x, f.y, f.cx, f.cy, f.rot];
/** The place of a shape that was to get `frame`; slides from 0. */
export const movedPlace = (slide: number, shape: number, frame: EmuFrame) => `moved=${[slide, shape, ...emu(frame)].join()}`;
/** The place of a paragraph that was to be emptied. */
export const emptiedPlace = (slide: number, shape: number, cell: [number, number] | null, para: number) => `emptied=${[slide, shape, para, ...(cell ?? [])].join()}`;
/** The place of an edit the file does not tell of: refused, or without an answer. */
export const REFUSED = "change";
const UNANSWERED = "asked";

/** Whether the file has the change kept at `place`: some line when it does, or when nobody can tell;
 * null for a place that is none of a change. */
export function changeAt(place: string | undefined, layout: PptxSlideLayout, paragraphs: SlideParagraph[]): string[] | null {
  const [kind, rest] = place?.split("=") ?? [];
  if (kind === REFUSED) return [];
  if (kind === UNANSWERED) return [""];
  const [slide, shape, ...at] = (rest ?? "").split(",").map(Number);
  if (kind === "moved") {
    const frame = frameOf(layout.slides[slide]?.shapes.find((s) => Number(s.id) === shape) ?? null);
    // The layout has the frame in points: a few EMU are lost on the way.
    return frame && emu(toEmuFrame(frame)).every((v, i) => Math.abs(v - at[i]) <= 20) ? [""] : [];
  }
  if (kind !== "emptied") return null;
  const cell = at.length > 1 ? ([at[1], at[2]] as [number, number]) : null;
  const p = paragraphs.find((q) => q.slide === slide && sameBody(q, shape, cell) && q.shapePara === at[0]);
  return p?.chars.join("").trim() ? [] : [""];
}

export interface SlideChangesOptions {
  edits: Pick<ReturnType<typeof useSlideEdits>, "changes">;
  port: Pick<SlidePort, "file" | "closing">;
  /** Writes what waits (a move with the arrow keys, a format); resolves once writes that have yet to
   * begin have ended, null when there are none. */
  flush: () => Promise<unknown> | null;
}

export function useSlideChanges(o: SlideChangesOptions) {
  const { changes } = o.edits;
  /** Set while the view goes away: its last writes run. */
  let leaving: Promise<void> | null = null;

  /** What the file does not have, or may not have yet. */
  function owed(): OwedChange | null {
    const refused = changes.refused ?? [];
    const list: SlideChange[] = [...refused, ...changes.open];
    if (!list.length) return null;
    const place = (list.length === 1 && list[0].place?.()) || (refused.length ? REFUSED : UNANSWERED);
    return { place, text: "", changed: [...new Set(list.map((c) => c.slide))] };
  }

  async function drain(begun: Promise<unknown> | null) {
    await begun;
    do await new Promise((r) => setTimeout(r, 10));
    while (changes.open.size);
  }

  function finish(window = false): Promise<void> | null {
    if (leaving) return leaving;
    changes.refused = [];
    const begun = o.flush();
    if (!begun && !changes.open.size && !changes.refused.length) {
      changes.refused = null;
      return null;
    }
    leaving = o.port.closing.lastWrites({ run: () => drain(begun), owed }, window).then(() => {
      leaving = null;
      changes.refused = null;
    });
    return leaving;
  }

  o.port.closing.onWindowClose(() => finish(true));
  onBeforeUnmount(() => void finish());
  watch(o.port.file.key, () => (changes.refused = null));

  return { finish, leaving: () => leaving };
}
