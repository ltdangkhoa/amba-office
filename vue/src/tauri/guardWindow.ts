/** Before the window closes, every editor of the page saves what is typed. */
import { getCurrentWindow } from "@tauri-apps/api/window";
import { canCloseAll } from "./shownFiles";

let guarding: Promise<() => void> | null = null;
let guards = 0;
/** The window is asked to close, and the editors have not answered yet. */
let asking = false;

const guard = () =>
  getCurrentWindow().onCloseRequested(async (event) => {
    // Asked again meanwhile: the first answer counts.
    if (asking) return event.preventDefault();
    asking = true;
    try {
      if (!(await canCloseAll())) event.preventDefault();
    } catch (e) {
      event.preventDefault();
      console.error("The editors could not be asked:", e);
    } finally {
      asking = false;
    }
  });

/**
 * Keeps the window open while an editor has something that is not saved; that editor says what. One call holds for every
 * editor of the page, those of later too, and several calls ask only once. Returns what ends it. The window needs the
 * permission `core:window:allow-destroy`.
 */
export async function guardWindow(): Promise<() => void> {
  guards++;
  let mine = true;
  const end = () => {
    if (!mine) return;
    mine = false;
    if (--guards) return;
    void guarding?.then((stop) => stop());
    guarding = null;
  };
  try {
    await (guarding ??= guard());
  } catch (e) {
    end();
    throw e;
  }
  return end;
}
