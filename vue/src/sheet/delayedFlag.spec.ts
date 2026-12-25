// The busy flag shows only after 300 ms, clears on end, and a stale end never
// clears a newer piece of work.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { delayedFlag, SHOW_AFTER_MS } from "./delayedFlag";

describe("delayedFlag", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("never flashes for work shorter than the delay", () => {
    const f = delayedFlag();
    const t = f.begin();
    vi.advanceTimersByTime(SHOW_AFTER_MS - 1);
    expect(f.shown.value).toBe(false);
    f.end(t);
    vi.advanceTimersByTime(1_000);
    expect(f.shown.value).toBe(false);
  });

  it("shows after the delay and clears on end", () => {
    const f = delayedFlag();
    const t = f.begin();
    vi.advanceTimersByTime(SHOW_AFTER_MS);
    expect(f.shown.value).toBe(true);
    f.end(t);
    expect(f.shown.value).toBe(false);
    expect(f.running()).toBe(false);
  });

  it("a stale end leaves a newer begin running; a bare end clears it", () => {
    const f = delayedFlag();
    const old = f.begin();
    vi.advanceTimersByTime(SHOW_AFTER_MS);
    const now = f.begin();
    f.end(old);
    expect(f.shown.value).toBe(true);
    f.end(now);
    expect(f.shown.value).toBe(false);
    f.begin();
    f.end();
    vi.advanceTimersByTime(SHOW_AFTER_MS);
    expect(f.shown.value).toBe(false);
  });

  it("a restart before the delay waits the full delay again", () => {
    const f = delayedFlag();
    f.begin();
    vi.advanceTimersByTime(200);
    f.begin();
    vi.advanceTimersByTime(200);
    expect(f.shown.value).toBe(false);
    vi.advanceTimersByTime(100);
    expect(f.shown.value).toBe(true);
  });
});
