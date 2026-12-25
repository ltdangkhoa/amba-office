import { describe, expect, it } from "vitest";
import { BURST_PAUSE_MS, burstFor, extendsStep, joinBurst, lostHistory, sealedBurst } from "./typingBurst";
import type { WordEditStep } from "./wordEditStep";

const text = (after: string): WordEditStep => ({ kind: "text", paragraph: 1, before: "", after });

describe("typing bursts (WH-fix-E)", () => {
  it("keys closer than the pause share a burst; a longer pause starts a new one", () => {
    const a = burstFor(undefined, 0);
    expect(burstFor(a, 300)).toBe(a);
    expect(burstFor(a, 300 + BURST_PAUSE_MS)).toBe(a);
    expect(burstFor(a, 301 + 2 * BURST_PAUSE_MS)).not.toBe(a);
  });

  it("joins each write onto the burst's previous one", () => {
    const b = burstFor(undefined, 0);
    const [t1, t2] = [text("a"), text("ab")];
    expect(joinBurst(b, t1)).toBeUndefined();
    expect(joinBurst(b, t2)).toBe(t1);
    expect(joinBurst(undefined, t2)).toBeUndefined();
  });

  it("a sealed burst (a paste, a moved caret) takes no further key", () => {
    const s = sealedBurst();
    expect(burstFor(s, 0)).not.toBe(s);
    const b = burstFor(undefined, 0);
    b.at = -Infinity;
    expect(burstFor(b, 10)).not.toBe(b);
  });

  it("each burst has its own id, kept while keys join it (WL6)", () => {
    const a = burstFor(undefined, 0);
    expect(burstFor(a, 100).id).toBe(a.id);
    expect(burstFor(a, 100 + 2 * BURST_PAUSE_MS).id).not.toBe(a.id);
    expect(sealedBurst().id).not.toBe(sealedBurst().id);
  });

  it("a write in the revision of the burst's last text step extends that step (WL6)", () => {
    const b = burstFor(undefined, 0);
    const t1: WordEditStep = { kind: "text", paragraph: 1, before: "", after: "a", revision: "r1" };
    joinBurst(b, t1);
    expect(extendsStep(b, { kind: "text", paragraph: 1, before: "a", after: "ab", revision: "r1" })).toBe(t1);
    expect(t1).toMatchObject({ before: "", after: "ab" });
    expect(extendsStep(b, { kind: "text", paragraph: 1, before: "ab", after: "abc", revision: "r2" })).toBeUndefined();
    expect(extendsStep(b, { kind: "text", paragraph: 2, before: "", after: "x", revision: "r1" })).toBeUndefined();
    expect(extendsStep(b, { kind: "text", paragraph: 1, before: "ab", after: "abc", revision: null })).toBeUndefined();
    expect(extendsStep(undefined, t1)).toBeUndefined();
    expect(t1.after).toBe("ab");
  });

  it("a write is missing from the history once a burst, and never in a file without one", () => {
    const step = (after: string, revision: string | null): WordEditStep => ({ kind: "text", paragraph: 1, before: "", after, revision });
    const missing = (revisions: Array<string | null>) => {
      const b = burstFor(undefined, 0);
      return revisions.map((r, i) => {
        const s = step(`${i}`, r);
        const lost = lostHistory(b, s);
        if (!extendsStep(b, s)) joinBurst(b, s);
        return lost;
      });
    };
    expect(missing(["r1", "r1", null, null])).toEqual([false, false, true, false]);
    expect(missing([null, null])).toEqual([false, false]);
    expect(lostHistory(undefined, step("a", null))).toBe(false);
  });
});
