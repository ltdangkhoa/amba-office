/**
 * The math of moving, resizing and rotating a shape on a slide. Pure: no DOM.
 *
 * A frame is the shape's unrotated box in slide points plus its rotation in degrees clockwise
 * about the box centre (what `a:xfrm` says). The slide is drawn at `scale` CSS px per point and
 * the file stores EMU (12 700 per point) and rotation in 60 000ths of a degree.
 */
import type { SlideShapeInfo } from "./types";

export const EMU_PER_PT = 12_700;
/** One full turn in 60 000ths of a degree. */
export const ROT_TURN = 21_600_000;
/** The smallest side a resize leaves, points. */
export const MIN_SIDE_PT = 2;
/** Arrow-key step, points (Shift: ten times). */
export const NUDGE_PT = 1;
/** Rotation snap with Shift, degrees. */
export const SNAP_DEG = 15;

export interface XfrmFrame {
  x: number;
  y: number;
  w: number;
  h: number;
  /** Degrees clockwise, [0, 360). */
  rot: number;
}

/** The frame as the file stores it. */
export interface EmuFrame {
  x: number;
  y: number;
  cx: number;
  cy: number;
  /** 60 000ths of a degree, [0, 21 600 000). */
  rot: number;
}

export type ResizeHandle = "n" | "ne" | "e" | "se" | "s" | "sw" | "w" | "nw";
export const RESIZE_HANDLES: ResizeHandle[] = ["nw", "n", "ne", "e", "se", "s", "sw", "w"];

export interface Pt {
  x: number;
  y: number;
}

// ─── Units ───

export const ptToEmu = (pt: number) => Math.round(pt * EMU_PER_PT);
export const emuToPt = (emu: number) => emu / EMU_PER_PT;
/** CSS pixels of the slide view to EMU. */
export const pxToEmu = (px: number, scale: number) => ptToEmu(px / scale);
/** EMU to CSS pixels of the slide view. */
export const emuToPx = (emu: number, scale: number) => emuToPt(emu) * scale;

export function normDeg(deg: number): number {
  const d = deg % 360;
  return d < 0 ? d + 360 : d;
}

/** The shape's own frame from the layout, or null when it has none (no box then). */
export function frameOf(shape: SlideShapeInfo | null): XfrmFrame | null {
  const f = shape?.frame;
  return f ? { x: f.x, y: f.y, w: f.w, h: f.h, rot: shape.rot ?? 0 } : null;
}

/** The frame in EMU and 60 000ths of a degree, rounded for the file. */
export function toEmuFrame(f: XfrmFrame): EmuFrame {
  return {
    x: ptToEmu(f.x),
    y: ptToEmu(f.y),
    cx: Math.max(0, ptToEmu(f.w)),
    cy: Math.max(0, ptToEmu(f.h)),
    rot: Math.round(normDeg(f.rot) * 60_000) % ROT_TURN,
  };
}

export function sameFrame(a: XfrmFrame, b: XfrmFrame): boolean {
  const e = toEmuFrame(a);
  const g = toEmuFrame(b);
  return e.x === g.x && e.y === g.y && e.cx === g.cx && e.cy === g.cy && e.rot === g.rot;
}

// ─── Geometry ───

function turn(p: Pt, deg: number): Pt {
  const r = (deg * Math.PI) / 180;
  const c = Math.cos(r);
  const s = Math.sin(r);
  return { x: p.x * c - p.y * s, y: p.x * s + p.y * c };
}

export const centerOf = (f: XfrmFrame): Pt => ({ x: f.x + f.w / 2, y: f.y + f.h / 2 });

export function moveFrame(f: XfrmFrame, dx: number, dy: number): XfrmFrame {
  return { ...f, x: f.x + dx, y: f.y + dy };
}

/** The side of the box (-1, 0, 1) each handle moves, per axis. */
const SIDES: Record<ResizeHandle, [number, number]> = {
  nw: [-1, -1],
  n: [0, -1],
  ne: [1, -1],
  e: [1, 0],
  se: [1, 1],
  s: [0, 1],
  sw: [-1, 1],
  w: [-1, 0],
};

/**
 * Drags `handle` by (dx, dy) slide points (as the pointer moved on the slide). The delta is
 * taken into the shape's own turned axes, the opposite side (corner or edge) stays where it
 * is, and the box never gets smaller than `MIN_SIDE_PT`. `keepAspect` (Shift) keeps w:h.
 */
export function resizeFrame(f: XfrmFrame, handle: ResizeHandle, dx: number, dy: number, keepAspect = false): XfrmFrame {
  const [sx, sy] = SIDES[handle];
  const d = turn({ x: dx, y: dy }, -f.rot);
  let w = Math.max(MIN_SIDE_PT, f.w + sx * d.x);
  let h = Math.max(MIN_SIDE_PT, f.h + sy * d.y);
  // The side a handle does not move stays centred on its axis when the other one drives the
  // aspect ratio, so an edge handle with Shift grows the box about its middle line.
  let ax = -sx;
  let ay = -sy;
  if (keepAspect && f.w > 0 && f.h > 0) {
    let k: number;
    if (sx !== 0 && sy !== 0) k = Math.max(w / f.w, h / f.h);
    else if (sx !== 0) k = w / f.w;
    else k = h / f.h;
    k = Math.max(k, MIN_SIDE_PT / f.w, MIN_SIDE_PT / f.h);
    w = f.w * k;
    h = f.h * k;
    if (sx === 0) ax = 0;
    if (sy === 0) ay = 0;
  }
  const c = centerOf(f);
  const fixed = turn({ x: (ax * f.w) / 2, y: (ay * f.h) / 2 }, f.rot);
  const anchor = { x: c.x + fixed.x, y: c.y + fixed.y };
  const back = turn({ x: (ax * w) / 2, y: (ay * h) / 2 }, f.rot);
  const nc = { x: anchor.x - back.x, y: anchor.y - back.y };
  return { x: nc.x - w / 2, y: nc.y - h / 2, w, h, rot: f.rot };
}

/** Angle of the point (px, py) around `c`, degrees clockwise from straight up. */
export function angleAround(c: Pt, p: Pt): number {
  return normDeg((Math.atan2(p.y - c.y, p.x - c.x) * 180) / Math.PI + 90);
}

/**
 * The rotation after the rotate handle went from `from` to `to` (slide points): the start
 * rotation plus the angle swept around the centre; `snap` (Shift) rounds it to `SNAP_DEG`.
 */
export function rotateFrame(f: XfrmFrame, from: Pt, to: Pt, snap = false): XfrmFrame {
  const c = centerOf(f);
  let rot = f.rot + (angleAround(c, to) - angleAround(c, from));
  if (snap) rot = Math.round(rot / SNAP_DEG) * SNAP_DEG;
  return { ...f, rot: normDeg(rot) % 360 };
}

/** Where an arrow key moves a shape: slide points (Shift: ten times). */
export function nudgeDelta(key: string, shift: boolean): Pt | null {
  const step = NUDGE_PT * (shift ? 10 : 1);
  switch (key) {
    case "ArrowLeft":
      return { x: -step, y: 0 };
    case "ArrowRight":
      return { x: step, y: 0 };
    case "ArrowUp":
      return { x: 0, y: -step };
    case "ArrowDown":
      return { x: 0, y: step };
    default:
      return null;
  }
}

/** The handle's centre on the slide, points (the rotate handle sits `gap` above the top edge). */
export function handlePoint(f: XfrmFrame, handle: ResizeHandle | "rot", gap = 0): Pt {
  const [sx, sy] = handle === "rot" ? [0, -1] : SIDES[handle];
  const local = { x: (sx * f.w) / 2, y: (sy * f.h) / 2 - (handle === "rot" ? gap : 0) };
  const c = centerOf(f);
  const t = turn(local, f.rot);
  return { x: c.x + t.x, y: c.y + t.y };
}
