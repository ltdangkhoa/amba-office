import { beforeEach, expect, it, vi } from "vitest";
import { commands } from "./commands";
import { deckCommands } from "./deckCommands";
import { invoke as call, office } from "./invoke";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });

const HALF = "\ud83d";
/** The arguments of the last call as they reach the app. */
const sent = () => JSON.stringify(invoke.mock.lastCall![1]);

beforeEach(() => invoke.mockReset().mockResolvedValue({}));

it("a comment on a document and the notes of a slide are sent without half an emoji", async () => {
  await commands.wordEdit("f1", { kind: "addComment", range: { from: { paragraph: 0, offset: 0 }, to: { paragraph: 0, offset: 3 } }, text: `Xem${HALF} lại😀`, author: "An" } as never, "1:2");
  expect(sent()).toContain('"Xem lại😀"');
  await deckCommands.edit("f1", { kind: "notes", slide: 1, text: `Ghi${HALF} chú😀` }, "1:2");
  expect(sent()).toContain('"Ghi chú😀"');
});

it("a call with nothing to leave out passes the very same arguments, bytes too", async () => {
  const args = { id: "f1", text: "chú😀", bytes: new Uint8Array([1, 2]) };
  await call("studio_any", args);
  expect(invoke.mock.lastCall![1]).toBe(args);
  await call("studio_any");
  expect(invoke.mock.lastCall).toEqual(["studio_any"]);
});

it("a command of the plugin is called by its full name", async () => {
  await office("tabs", { id: "f1" });
  expect(invoke.mock.lastCall).toEqual(["plugin:amba-office-tauri|tabs", { id: "f1" }]);
});
