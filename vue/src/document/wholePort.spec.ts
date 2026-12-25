// The host behind a port gets whole texts; all else of the port is its own.
import { expect, it, vi } from "vitest";
import { wholeCalls } from "amba-office-render";
import { withWholeCalls } from "./wholePort";

const HALF = "\ud83d";

it("leaves a half out and passes whole texts, places and bytes on as they are", () => {
  const write = vi.fn((..._: unknown[]) => "done");
  const port = withWholeCalls({ host: () => ({ write }) }, wholeCalls);
  const [range, bytes] = [{ from: 1, fromText: "a\u{1f600}" }, new Uint8Array(3)];
  expect(port.host().write(range, bytes, `x${HALF}y\u{1f600}`, "1:2@3", undefined)).toBe("done");
  const args = write.mock.calls[0];
  expect(args.slice(2)).toEqual(["xy\u{1f600}", "1:2@3", undefined]);
  expect([args[0] === range, args[1] === bytes]).toEqual([true, true]);
});

it("asks the port each time and keeps the calls of one host", () => {
  const [a, b] = [{ who: () => "a" }, { who: () => "b" }];
  let shown: typeof a | null = a;
  let busy = false;
  const own = { host: () => shown, get busy() { return busy; } };
  const port = withWholeCalls(own, wholeCalls);
  expect(port.host()).toBe(port.host());
  shown = b;
  busy = true;
  expect([port.host()?.who(), port.busy]).toEqual(["b", true]);
  shown = null;
  expect(port.host()).toBeNull();
});
