/**
 * The one way the page calls a command. Half an emoji in any text (a paste, cut text) makes the JSON of
 * the whole call unreadable: it is refused before the command runs, and so is every retry. So halves are
 * left out here. An editor that counts places in its text takes them out itself.
 */
import { invoke as call, type InvokeArgs, type InvokeOptions } from "@tauri-apps/api/core";
import { wholeValue } from "amba-office-render";

export function invoke<T>(cmd: string, ...rest: [args?: InvokeArgs, options?: InvokeOptions]): Promise<T> {
  if (rest.length) rest[0] = wholeValue(rest[0]);
  return call<T>(cmd, ...rest);
}

/** Calls the command `cmd` of the plugin that has the files. Only here is it known by its full name. */
export const office = <T>(cmd: string, ...rest: [args?: InvokeArgs, options?: InvokeOptions]) => invoke<T>(`plugin:amba-office-tauri|${cmd}`, ...rest);
