// @vitest-environment jsdom
import { beforeEach, expect, it, vi } from "vitest";

const page = vi.hoisted(() => ({
  ask: null as ((e: { preventDefault(): void }) => Promise<void>) | null,
  stopped: 0,
  canClose: vi.fn(),
}));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    onCloseRequested: async (ask: typeof page.ask) => {
      page.ask = ask;
      return () => (page.stopped++, (page.ask = null));
    },
  }),
}));
vi.mock("./shownFiles", () => ({ canCloseAll: page.canClose }));
const { guardWindow } = await import("./guardWindow");

/** Whether the window closes when it is asked to. */
async function closes(): Promise<boolean> {
  let stays = false;
  await page.ask!({ preventDefault: () => (stays = true) });
  return !stays;
}

beforeEach(() => {
  page.canClose.mockReset();
  page.stopped = 0;
});

it("closes the window once every editor can close", async () => {
  const stop = await guardWindow();
  page.canClose.mockResolvedValueOnce(false).mockResolvedValueOnce(true).mockRejectedValueOnce(new Error("no answer"));
  vi.spyOn(console, "error").mockImplementation(() => {});
  expect([await closes(), await closes(), await closes()]).toEqual([false, true, false]);
  stop();
});

it("asks once while it is still asking", async () => {
  const stop = await guardWindow();
  let answer!: (can: boolean) => void;
  page.canClose.mockReturnValueOnce(new Promise((done) => (answer = done)));
  const first = closes();
  expect(await closes()).toBe(false);
  answer(true);
  expect(await first).toBe(true);
  expect(page.canClose).toHaveBeenCalledTimes(1);
  stop();
});

it("holds until the last that asked for it ends it", async () => {
  const [a, b] = await Promise.all([guardWindow(), guardWindow()]);
  a();
  a();
  expect(page.ask).not.toBeNull();
  b();
  await vi.waitFor(() => expect(page.stopped).toBe(1));
  const again = await guardWindow();
  expect(page.ask).not.toBeNull();
  again();
});
