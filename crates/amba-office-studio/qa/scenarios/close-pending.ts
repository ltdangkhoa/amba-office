import { invoke } from "@tauri-apps/api/core";
import { fileBytes, openFromTree, projectWith } from "amba-office-qa/files";
import { allowRelaunch } from "amba-office-qa/harness";
import type { Scenario } from "amba-office-qa/scenario";
import { input, list, onDisk, showsText, sound, theEnd, typeOpen, unchanged } from "../steps";

const FILE = "desk/book.xlsx";

const scenario: Scenario = {
  ref: "close-pending",
  title: "The window closes while a cell is open",
  async run(h) {
    if (h.config.phase !== 2) {
      const p = await projectWith(h, "pending", [["grid-xlsx", FILE]]);
      const before = await fileBytes(p.abs(FILE));
      await openFromTree(FILE);
      const ok = await h.step("pending-1", "A cell is open", "Type into B2 without pressing Enter: the file does not have it yet.", async (s) => {
        await typeOpen(1, 1, "typed");
        s.check(input()?.value === "typed", "the cell is open with the text");
        await unchanged(s, p.abs(FILE), before, "the file");
      });
      if (!ok) return;
      await allowRelaunch(h);
      await invoke("qa_close_window", { relaunch: true });
      await theEnd();
    }

    const p = await projectWith(h, "pending", []);
    await h.step("pending-2", "The text was saved", "Close the window, start the app again and open the file: B2 has the text.", async (s) => {
      const names = (await list(p.abs("desk"))).join();
      s.check(names === "book.xlsx", `the folder holds: ${names}`);
      const at = await onDisk(p, FILE);
      s.check(at("B2") === "typed", `B2 in the file: ${at("B2")}`);
      s.check(at("A1") === "R1A", `A1 in the file: ${at("A1")}`);
      await sound(s, p.abs(FILE));
      await openFromTree(FILE);
      await showsText(1, 1, "typed");
    });
  },
};
export default scenario;
