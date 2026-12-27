/** The commands of the studio's own Rust side. */
import { invoke } from "@tauri-apps/api/core";
import type { NumberLocale } from "amba-office-render";
import type { OpenedFiles } from "amba-office-vue/tauri";

/** The files named on the command line, and the language and the signs of this computer. */
export const startup = () => invoke<{ opened: OpenedFiles; language: string | null; numbers: NumberLocale | null }>("studio_startup");
/** The answer to `studio-closing`: whether everything typed is saved. */
export const closeReady = (ready: boolean) => invoke<void>("studio_close_ready", { ready });
