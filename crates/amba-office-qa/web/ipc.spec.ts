import { expect, it } from "vitest";
import { commandOf } from "./ipc";

it("names the command of a request as the app that has it does", () => {
  expect(commandOf("ipc://localhost/docx_page_layout")).toBe("docx_page_layout");
  expect(commandOf(new URL("http://ipc.localhost/qa_log?x"))).toBe("qa_log");
  // As Tauri sends it.
  expect(commandOf(`ipc://localhost/${encodeURIComponent("plugin:amba-office-tauri|word_layout")}`)).toBe("word_layout");
  expect(commandOf("ipc://localhost/plugin%3Aevent%7Clisten")).toBe("plugin:event|listen");
  expect(commandOf("https://example.org/word_layout")).toBe("");
});
