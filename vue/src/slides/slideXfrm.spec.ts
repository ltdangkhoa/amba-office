import { describe, expect, it } from "vitest";
import {
  angleAround,
  centerOf,
  emuToPx,
  handlePoint,
  moveFrame,
  nudgeDelta,
  ptToEmu,
  pxToEmu,
  resizeFrame,
  rotateFrame,
  sameFrame,
  toEmuFrame,
  type XfrmFrame,
} from "./slideXfrm";

const box = (rot = 0): XfrmFrame => ({ x: 100, y: 50, w: 200, h: 100, rot });
const near = (a: number, b: number, d = 1e-6) => expect(Math.abs(a - b)).toBeLessThan(d);

describe("units", () => {
  it("converts points, EMU and canvas pixels", () => {
    expect(ptToEmu(1)).toBe(12700);
    expect(pxToEmu(150, 1.5)).toBe(1270000);
    expect(emuToPx(1270000, 1.5)).toBe(150);
    expect(pxToEmu(emuToPx(914400, 0.8), 0.8)).toBe(914400);
  });

  it("writes the frame in EMU and the rotation in 60000ths, reduced to one turn", () => {
    expect(toEmuFrame({ x: 1, y: 2, w: 3, h: 4, rot: 90 })).toEqual({ x: 12700, y: 25400, cx: 38100, cy: 50800, rot: 5400000 });
    expect(toEmuFrame({ ...box(), rot: 360 }).rot).toBe(0);
    expect(toEmuFrame({ ...box(), rot: -90 }).rot).toBe(16200000);
  });

  it("compares frames at EMU precision", () => {
    expect(sameFrame(box(), { ...box(), x: 100 + 1e-9 })).toBe(true);
    expect(sameFrame(box(), moveFrame(box(), 1, 0))).toBe(false);
  });
});

describe("move and nudge", () => {
  it("moves by the pointer delta", () => {
    expect(moveFrame(box(30), 5, -7)).toEqual({ x: 105, y: 43, w: 200, h: 100, rot: 30 });
  });

  it("nudges one point, Shift ten", () => {
    expect(nudgeDelta("ArrowLeft", false)).toEqual({ x: -1, y: 0 });
    expect(nudgeDelta("ArrowDown", true)).toEqual({ x: 0, y: 10 });
    expect(nudgeDelta("a", false)).toBeNull();
  });
});

describe("resize", () => {
  it("drags the south-east corner and keeps the north-west one", () => {
    const f = resizeFrame(box(), "se", 40, 20);
    expect(f).toEqual({ x: 100, y: 50, w: 240, h: 120, rot: 0 });
  });

  it("drags the north-west corner and keeps the south-east one", () => {
    const f = resizeFrame(box(), "nw", -30, -10);
    expect([f.x, f.y, f.w, f.h]).toEqual([70, 40, 230, 110]);
  });

  it("an edge handle changes one side only", () => {
    expect(resizeFrame(box(), "e", 50, 99)).toEqual({ x: 100, y: 50, w: 250, h: 100, rot: 0 });
    expect(resizeFrame(box(), "n", 99, -25)).toEqual({ x: 100, y: 25, w: 200, h: 125, rot: 0 });
  });

  it("Shift on a corner keeps the aspect ratio by the larger change", () => {
    const f = resizeFrame(box(), "se", 100, 5, true);
    near(f.w / f.h, 2);
    expect(f.w).toBe(300);
    expect([f.x, f.y]).toEqual([100, 50]);
  });

  it("Shift on an edge scales the other side about the middle line", () => {
    const f = resizeFrame(box(), "e", 100, 0, true);
    expect(f.w).toBe(300);
    expect(f.h).toBe(150);
    near(f.y + f.h / 2, 100);
    expect(f.x).toBe(100);
  });

  it("never goes below the minimum side or flips", () => {
    const f = resizeFrame(box(), "se", -500, -500);
    expect(f.w).toBe(2);
    expect(f.h).toBe(2);
    expect([f.x, f.y]).toEqual([100, 50]);
  });

  it("works along the turned axes: a 90 degree shape grows along the screen's y", () => {
    // Turned a quarter turn clockwise, the shape's east side faces down the screen.
    const f = resizeFrame(box(90), "e", 0, 40);
    near(f.w, 240);
    near(f.h, 100);
    // The west side (the fixed one) is still at the same screen point.
    const west = handlePoint(box(90), "w");
    const after = handlePoint(f, "w");
    near(after.x, west.x);
    near(after.y, west.y);
    // And the east side moved down by 40.
    near(handlePoint(f, "e").y, handlePoint(box(90), "e").y + 40);
  });

  it("keeps the opposite corner fixed at any angle", () => {
    for (const rot of [0, 17, 45, 133, 270]) {
      const f0 = box(rot);
      const f = resizeFrame(f0, "ne", 31, -12);
      const was = handlePoint(f0, "sw");
      const now = handlePoint(f, "sw");
      near(now.x, was.x, 1e-6);
      near(now.y, was.y, 1e-6);
      expect(f.rot).toBe(rot);
    }
  });

  it("a rotated Shift resize keeps the ratio and the fixed corner", () => {
    const f0 = box(30);
    const f = resizeFrame(f0, "se", 60, 10, true);
    near(f.w / f.h, 2, 1e-9);
    const was = handlePoint(f0, "nw");
    const now = handlePoint(f, "nw");
    near(now.x, was.x);
    near(now.y, was.y);
  });
});

describe("rotate", () => {
  it("measures the angle clockwise from straight up", () => {
    const c = { x: 0, y: 0 };
    near(angleAround(c, { x: 0, y: -10 }), 0);
    near(angleAround(c, { x: 10, y: 0 }), 90);
    near(angleAround(c, { x: 0, y: 10 }), 180);
    near(angleAround(c, { x: -10, y: 0 }), 270);
  });

  it("turns by the swept angle", () => {
    const f = box(10);
    const c = centerOf(f);
    const from = { x: c.x, y: c.y - 80 };
    const to = { x: c.x + 80, y: c.y };
    near(rotateFrame(f, from, to).rot, 100);
    near(rotateFrame(f, to, from).rot, 280);
  });

  it("Shift snaps to 15 degrees", () => {
    const f = box();
    const c = centerOf(f);
    const to = { x: c.x + 100 * Math.sin((38 * Math.PI) / 180), y: c.y - 100 * Math.cos((38 * Math.PI) / 180) };
    near(rotateFrame(f, { x: c.x, y: c.y - 100 }, to, true).rot, 45);
    near(rotateFrame(f, { x: c.x, y: c.y - 100 }, to, false).rot, 38, 1e-6);
  });

  it("keeps the box and wraps past a full turn", () => {
    const f = box(350);
    const c = centerOf(f);
    const r = rotateFrame(f, { x: c.x, y: c.y - 10 }, { x: c.x + 10, y: c.y }, false);
    near(r.rot, 80);
    expect([r.x, r.y, r.w, r.h]).toEqual([100, 50, 200, 100]);
  });
});

describe("handles", () => {
  it("places the handles on the turned box and the rotate handle above the top edge", () => {
    const f = box(90);
    const c = centerOf(f);
    const top = handlePoint(f, "rot", 20);
    // Turned a quarter turn the top faces right.
    near(top.x, c.x + 50 + 20);
    near(top.y, c.y);
    const se = handlePoint(box(), "se");
    expect([se.x, se.y]).toEqual([300, 150]);
  });
});
