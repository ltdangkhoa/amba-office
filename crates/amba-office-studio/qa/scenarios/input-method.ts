/**
 * The first letter of a word on a selected cell, through the web view's own side of an input
 * method: whether macOS is offered an input context there, and text composed through
 * `NSTextInputClient`. Which keys a keyboard composes from is up to a person's test.
 */
import { invoke } from "@tauri-apps/api/core";
import { frames, sleep, waitFor } from "amba-office-qa/dom";
import { fileBytes, openFromTree, projectWith, sameBytes } from "amba-office-qa/files";
import { clickCell, grid, gridKey } from "amba-office-qa/grid";
import type { Scenario } from "amba-office-qa/scenario";
import { edits, enter, input, onDisk, shown, sound, written } from "../steps";

const FILE = "desk/book.xlsx";
/** `đặt`, as it grows. */
const MARKED = ["d", "đ", "đa", "đă", "đặ"];

/** What an input method does; whether the web view offered it a context. */
const method = (what: "context" | "mark" | "insert", text = "") => invoke<boolean>("qa_input_method", { what, text });

const scenario: Scenario = {
  ref: "input-method",
  title: "The first letter reaches the input method",
  async run(h) {
    const p = await projectWith(h, "input-method", [["grid-xlsx", FILE]]);
    await openFromTree(FILE);
    await waitFor(() => !!grid().geometry.value && shown(0, 0) !== "", "the sheet");

    await h.step("ime-1", "A selected cell takes an input method", "Click A1 without opening it: the web view has an input context, so macOS hands the first key to the input method.", async (s) => {
      await clickCell(0, 0);
      const offered = await waitFor(() => method("context").then((yes) => yes || null), "an input context", 5000).catch(() => false);
      s.check(!input(), "no cell is open");
      s.check(offered === true, "the web view offers an input context");
    });

    await h.step("ime-2", "đặt, from its first letter", "Compose d, đ, đa, đă, đặ on the selected cell and finish with đặt. The cell holds exactly đặt; undo gives the file back byte for byte.", async (s) => {
      const before = await fileBytes(p.abs(FILE));
      await clickCell(0, 0);
      await frames(2);
      const seen: string[] = [];
      for (const text of MARKED) {
        await method("mark", text);
        await waitFor(() => input()?.value === text, `"${text}" in the cell`, 2000).catch(() => {});
        seen.push(input()?.value ?? "closed");
      }
      s.check(seen.join() === MARKED.join(), `the open cell shows each letter: ${seen.join(", ")}`);
      await method("insert", "đặt");
      await waitFor(() => input()?.value === "đặt", "the word", 2000).catch(() => {});
      await sleep(100);
      s.must(input()?.value === "đặt", `the open cell holds "${input()?.value ?? "nothing: it is closed"}"`);
      await s.shot("composed");
      enter();
      await written();
      s.check((await onDisk(p, FILE))("A1") === "đặt", `A1 in the file: "${(await onDisk(p, FILE))("A1")}"`);
      await sound(s, p.abs(FILE));
      const undos = edits().undo;
      await gridKey("z", { meta: true });
      await waitFor(() => edits().undo === undos - 1, "the undo");
      await written();
      s.check(sameBytes(before, await fileBytes(p.abs(FILE))), "undo gives the file back byte for byte");
    });
  },
};
export default scenario;
