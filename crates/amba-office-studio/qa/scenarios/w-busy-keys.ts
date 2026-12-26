/** The package's scenario in the studio: a test holds the file's lock, and the other writer is another program. */
import { invoke } from "@tauri-apps/api/core";
import { wordBusyKeys } from "amba-office-qa/scenarios/w-busy-keys";
import { writeOps } from "../steps";

export default wordBusyKeys({
  lock: (path, ms) => invoke("qa_lock_file", { path, ms }),
  locked: (path) => invoke("qa_file_locked", { path }),
  untold: true,
  write: (_, abs, ops) => writeOps(abs, ops),
});
