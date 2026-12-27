// @vitest-environment jsdom
// The sample of the guide: it is the file that the type check reads, and it runs.
import { mount } from "@vue/test-utils";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, it, vi } from "vitest";
import { tauri } from "./shellPort.testkit";

const page = vi.hoisted(() => ({ guards: 0 }));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ onCloseRequested: async () => (page.guards++, () => {}) }) }));

const DOCS = resolve(import.meta.dirname, "../../docs");
const read = (file: string) => readFileSync(resolve(DOCS, file), "utf8");

it("stands in the guide as it is checked", () => {
  expect(read("TAURI.md")).toContain(`\`\`\`vue\n${read("tauri/App.vue")}\`\`\`\n`);
});

it("opens its file, and another once the first can close", async () => {
  const opened: unknown[] = [];
  tauri.invoke.mockImplementation(async (command: string, args: { path: string }) => {
    if (command === "plugin:amba-office|locale") return "vi-VN";
    if (command !== "plugin:amba-office|open_path") return undefined;
    opened.push(args.path);
    throw { kind: "failed", code: "not_found", message: "not there", currentVersion: null };
  });
  const { default: App } = await import("../../docs/tauri/App.vue");
  const w = mount(App);
  await vi.waitFor(() => expect(w.find(".pane-state").exists()).toBe(true));
  await w.findAll("button")[0].trigger("click");
  await vi.waitFor(() => expect(opened).toEqual(["/home/kim/Documents/Budget.xlsx", "/home/kim/Documents/Letter.docx"]));
  expect(page.guards).toBe(1);
  w.unmount();
});
