/** The package's scenario in the studio: a run is a file that a test holds, and the agent is another program. */
import { invoke } from "@tauri-apps/api/core";
import { wordAgentRunKeys } from "amba-office-qa/scenarios/w-agent-run-keys";
import { outside } from "../steps";

export default wordAgentRunKeys({
  async write(_, abs, ops) {
    const next = `${abs}.next`;
    await invoke("qa_word_ops", { from: abs, to: next, ops });
    await outside("move", next, abs);
  },
  // The line under the tabs says what a closed file did not get.
  keptNotices: () => [document.querySelector("[data-testid='studio-notice'] span")?.textContent?.trim() ?? ""].filter(Boolean),
});
