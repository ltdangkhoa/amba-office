/**
 * The pages of a document kept back while a step acts: the answers to the app's layout commands
 * wait until the step lets them through, so what is done meanwhile is done on the old pages, on a
 * fast machine as on a slow one. The IPC transport (`fetch` of `ipc://localhost/<command>`) is
 * wrapped, as `traceIpc` does; the app itself is not changed.
 */
import { waitFor } from "./dom";

interface Gate {
  commands: readonly string[];
  /** Layout commands sent since it was closed. */
  asked: number;
  opened: Promise<void>;
}

let gate: Gate | null = null;
let wrapped = false;

function wrap() {
  if (wrapped) return;
  wrapped = true;
  const orig = window.fetch.bind(window);
  window.fetch = async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    const m = /^(?:ipc:\/\/localhost|https?:\/\/ipc\.localhost)\/([^/?#]+)/.exec(url);
    const g = gate;
    if (!g || !m || !g.commands.includes(decodeURIComponent(m[1]))) return orig(input, init);
    g.asked++;
    const res = await orig(input, init);
    await g.opened;
    return res;
  };
}

/**
 * Runs `job` with the answers to `commands` kept back. They come through once `job` is done and the
 * app has asked for the new pages; that it asked is what proves they were kept back.
 */
export async function withPagesHeld(commands: readonly string[], job: () => Promise<void>): Promise<void> {
  wrap();
  let open = () => {};
  const g: Gate = { commands, asked: 0, opened: new Promise<void>((r) => (open = r)) };
  gate = g;
  try {
    await job();
    await waitFor(() => g.asked > 0, "the app asking for the new pages", 15_000);
  } finally {
    gate = null;
    open();
  }
}
