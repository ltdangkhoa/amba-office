// The packages of this repository are replaced under the same address: a window may not keep them.
import { expect, it, vi } from "vitest";
// @ts-expect-error A script without types.
import { freshPackages } from "../scripts/fresh-packages.mjs";

it("lets no window keep the files of our packages, and leaves the others to Vite", () => {
  const use = vi.fn();
  freshPackages().configureServer({ middlewares: { use } });
  const answer = (url: string) => {
    const sent: Record<string, unknown> = {};
    const res = { setHeader: (name: string, value: unknown) => void (sent[name] = value) };
    const next = vi.fn();
    use.mock.calls[0][0]({ url }, res, next);
    expect(next).toHaveBeenCalledOnce();
    res.setHeader("Cache-Control", "max-age=31536000,immutable");
    res.setHeader("Etag", "e");
    return sent;
  };
  expect(answer("/node_modules/amba-office-vue/src/index.ts?v=1")).toEqual({ "Cache-Control": "no-cache", Etag: "e" });
  expect(answer("/node_modules/.vite/deps/vue.js?v=1")["Cache-Control"]).toContain("immutable");
});
