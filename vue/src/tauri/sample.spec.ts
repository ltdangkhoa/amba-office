// @vitest-environment jsdom
// The samples of the guide: they are the files that the type check reads, and they run.
import { mount } from "@vue/test-utils";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, it, vi } from "vitest";
import { tauri } from "./shellPort.testkit";

const page = vi.hoisted(() => ({ guards: 0 }));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ onCloseRequested: async () => (page.guards++, () => {}) }) }));

const DOCS = resolve(import.meta.dirname, "../../docs");
const read = (file: string) => readFileSync(resolve(DOCS, file), "utf8");

it("stand in the guide as they are checked", () => {
  expect(read("TAURI.md")).toContain(`\`\`\`ts\n${read("tauri/plain.ts")}\`\`\`\n`);
  expect(read("TAURI.md")).toContain(`\`\`\`vue\n${read("tauri/App.vue")}\`\`\`\n`);
});

/** A plugin that has no file. Returns the paths it was asked for. */
function nothingThere() {
  const opened: unknown[] = [];
  tauri.invoke.mockImplementation(async (command: string, args: { path: string }) => {
    if (command === "plugin:amba-office-tauri|locale") return "vi-VN";
    if (command !== "plugin:amba-office-tauri|open_path") return undefined;
    opened.push(args.path);
    throw { kind: "failed", code: "not_found", message: "not there", currentVersion: null };
  });
  return opened;
}
const BOTH = ["/home/kim/Documents/Budget.xlsx", "/home/kim/Documents/Letter.docx"];

it("with Vue: opens its file, and another once the first can close", async () => {
  const opened = nothingThere();
  const { default: App } = await import("../../docs/tauri/App.vue");
  const w = mount(App);
  await vi.waitFor(() => expect(w.find(".pane-state").exists()).toBe(true));
  await w.findAll("button")[0].trigger("click");
  await vi.waitFor(() => expect(opened).toEqual(BOTH));
  expect(page.guards).toBe(1);
  w.unmount();
});

it("without Vue: the same", async () => {
  const opened = nothingThere();
  document.body.innerHTML = '<button id="letter"></button><span id="state"></span><main id="editor"></main>';
  await import("../../docs/tauri/plain");
  await vi.waitFor(() => expect(document.querySelector("#editor .pane-state")).not.toBeNull());
  document.getElementById("letter")!.click();
  await vi.waitFor(() => expect(opened).toEqual(BOTH));
  // One for the whole page, with the sample above.
  expect(page.guards).toBe(1);
});
