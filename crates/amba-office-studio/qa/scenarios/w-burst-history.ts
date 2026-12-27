/** The package's scenario. What is written, and as which revision, is read from the answers of the command that writes. */
import { commandOf } from "amba-office-qa/ipc";
import type { Scenario } from "amba-office-qa/scenario";
import { burstHistory } from "amba-office-qa/scenarios/w-burst-history";
import { BURST_PAUSE_MS } from "amba-office-vue/word";

const COMMAND = "word_edit";
/** The revision of each write since the last count. */
let written: Promise<string>[] = [];

const shared = burstHistory({
  pauseMs: BURST_PAUSE_MS,
  editCommand: COMMAND,
  async counts() {
    const all = await Promise.all(written.splice(0));
    const revisions = new Set(all).size;
    return { writes: all.length, revisions, amended: all.length - revisions };
  },
});

const scenario: Scenario = {
  ...shared,
  async run(h) {
    const send = window.fetch;
    written = [];
    window.fetch = async (input: RequestInfo | URL, init?: RequestInit) => {
      const answer = await send.call(window, input, init);
      if (commandOf(input) === COMMAND && answer.headers.get("Tauri-Response") === "ok") {
        const copy = answer.clone();
        written.push(copy.json().then((w: { revisionId: string }) => w.revisionId));
      }
      return answer;
    };
    try {
      await shared.run(h);
    } finally {
      window.fetch = send;
    }
  },
};
export default scenario;
