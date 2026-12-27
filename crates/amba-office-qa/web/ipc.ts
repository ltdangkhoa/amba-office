/** The commands an app sends, read from the requests of Tauri's IPC transport. */

/** What stands before a command of the plugin that comes with the editors. */
const PLUGIN = "plugin:amba-office-tauri|";

/**
 * The command that a `fetch` of `ipc://localhost/<command>` asks for; "" when it is no such request.
 * One of the plugin `amba-office` goes by its own name, such as `word_layout`.
 */
export function commandOf(input: RequestInfo | URL): string {
  const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
  const sent = /^(?:ipc:\/\/localhost|https?:\/\/ipc\.localhost)\/([^/?#]+)/.exec(url)?.[1];
  const cmd = sent ? decodeURIComponent(sent) : "";
  return cmd.startsWith(PLUGIN) ? cmd.slice(PLUGIN.length) : cmd;
}
