/** The package's scenario in the studio: the other writer uses the plugin's own commands, or puts a whole file in place. */
import { invoke } from "@tauri-apps/api/core";
import { wordRedoForeign } from "amba-office-qa/scenarios/redo-foreign";
import { wordWriter } from "../others";
import { outside } from "../steps";

export default wordRedoForeign({
  ...wordWriter,
  async overwrite(abs, kind) {
    const next = `${abs}.next`;
    await invoke("qa_fixture", { kind, path: next });
    await outside("move", next, abs);
  },
});
