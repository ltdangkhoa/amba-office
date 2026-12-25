// The one line over the grid that all parts of the editor and its host share.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useSheetNotice } from "./useSheetNotice";
import { sheetText } from ".";

const BUSY = sheetText("canvas_edit_busy_notice");
const setup = () => useSheetNotice({ busy: () => BUSY });

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

describe("the busy notice", () => {
  it("many refused actions in a row are one notice, which is not started again", () => {
    const n = setup();
    n.showNotice(BUSY, "warn", 4000);
    for (let i = 0; i < 3; i++) {
      vi.advanceTimersByTime(1000);
      n.showNotice(BUSY, "warn", 4000);
      expect(n.notice.value).toBe(BUSY);
    }
    vi.advanceTimersByTime(1000);
    expect(n.notice.value).toBeNull();
    // The next one after it is a new one.
    n.showNotice(BUSY, "warn", 4000);
    expect(n.notice.value).toBe(BUSY);
  });

  it("never covers an error, nor changes how long that shows", () => {
    const n = setup();
    n.showNotice("Not saved: not here", "warn", 4000);
    vi.advanceTimersByTime(3000);
    n.showNotice(BUSY, "warn", 4000);
    expect(n.notice.value).toBe("Not saved: not here");
    vi.advanceTimersByTime(1000);
    expect(n.notice.value).toBeNull();
  });

  it("takes the place of a warning, so that a refusal is not silent", () => {
    const n = setup();
    n.showNotice("The cells have moved", "warn", 4000, false);
    n.showNotice(BUSY, "warn", 4000);
    expect([n.notice.value, n.noticeTone.value]).toEqual([BUSY, "warn"]);
  });

  it("takes the place of what was done before, and gives way to an error", () => {
    const n = setup();
    n.showNotice("Copied 3 cells");
    n.showNotice(BUSY, "warn", 4000);
    expect([n.notice.value, n.noticeTone.value]).toEqual([BUSY, "warn"]);
    n.showNotice("Not saved: not here", "warn", 4000);
    expect(n.notice.value).toBe("Not saved: not here");
  });
});
