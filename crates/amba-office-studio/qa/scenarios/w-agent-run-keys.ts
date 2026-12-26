/** The package's scenario in the studio: a run is a file that a test holds, and the agent is another program. */
import { wordAgentRunKeys } from "amba-office-qa/scenarios/w-agent-run-keys";
import { writeOps } from "../steps";

export default wordAgentRunKeys({
  write: (_, abs, ops) => writeOps(abs, ops),
  // The line under the tabs says what a closed file did not get.
  keptNotices: () => [document.querySelector("[data-testid='studio-notice'] span")?.textContent?.trim() ?? ""].filter(Boolean),
});
