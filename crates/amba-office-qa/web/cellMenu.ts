/**
 * The grouped cell context menu (Insert ▸, Delete ▸, Sort & filter ▸ …): finds an item by its
 * `data-item-id`, opening the submenu rows the way the user would (a click) until it shows.
 */
import { click, frames, waitFor } from "./dom";

const menuRows = () => Array.from(document.querySelectorAll<HTMLElement>('[role="menu"] [aria-haspopup="menu"]'));

export const itemOf = (id: string) => document.querySelector<HTMLElement>(`[data-item-id="${id}"]`);

/** The menu item `id`, wherever it lives: at the top level or inside a submenu. */
export async function menuItem(id: string, timeout = 5000): Promise<HTMLElement> {
  await waitFor(() => document.querySelector('[role="menu"]'), "the context menu", timeout);
  return waitFor(
    async () => {
      const found = itemOf(id);
      if (found) return found;
      // Open each closed group in turn (clicking an open one would leave it open: it only opens).
      for (const row of menuRows()) {
        if (row.getAttribute("aria-expanded") === "true") continue;
        click(row);
        await frames(3);
        const now = itemOf(id);
        if (now) return now;
      }
      return null;
    },
    `the menu item ${id}`,
    timeout,
  );
}
