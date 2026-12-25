import { afterAll, beforeAll, expect, it, vi } from "vitest";
import { withPagesHeld } from "./pagesHeld";

const real = window.fetch;
const sent = vi.fn(async (_: RequestInfo | URL) => new Response("ok"));
beforeAll(() => void (window.fetch = sent as unknown as typeof fetch));
afterAll(() => void (window.fetch = real));

it("keeps back the answers of the named commands only, until the job is done", async () => {
  const seen: string[] = [];
  const ask = (cmd: string) => window.fetch(`ipc://localhost/${cmd}`).then(() => void seen.push(cmd));
  let layout: Promise<void> | undefined;
  await withPagesHeld(["page_layout"], async () => {
    layout = ask("page_layout");
    await ask("page_layout_check");
    await new Promise((r) => setTimeout(r, 20));
    expect(sent).toHaveBeenCalledTimes(2);
    expect(seen).toEqual(["page_layout_check"]);
  });
  await layout;
  expect(seen).toEqual(["page_layout_check", "page_layout"]);
  await ask("page_layout");
  expect(seen).toHaveLength(3);
});

it("lets the answers through when the job fails", async () => {
  let layout: Promise<Response> | undefined;
  await expect(
    withPagesHeld(["page_layout"], async () => {
      layout = window.fetch("ipc://localhost/page_layout");
      throw new Error("no");
    }),
  ).rejects.toThrow("no");
  expect((await layout!).ok).toBe(true);
});
