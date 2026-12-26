/** Whether a person can press the controls of a format bar: a test id also finds a button that is cut off or covered. */
import { byTestId, click, frames, press, waitFor } from "./dom";

/** `el` is what the pointer meets at its middle and close to its two ends. */
export function reachable(el: HTMLElement): boolean {
  const r = el.getBoundingClientRect();
  if (!r.width || !r.height) return false;
  const y = r.top + r.height / 2;
  return [r.left + 2, r.left + r.width / 2, r.right - 2].every((x) => el.contains(document.elementFromPoint(x, y)));
}

const name = (el: HTMLElement) => (el.dataset.testid ?? "").slice(3);
/** The controls inside `el`, without the ones of the "more" menu and without what an open popup holds. */
const controlsIn = (el: Element) => Array.from(el.querySelectorAll<HTMLElement>("[data-testid^='fb-']")).filter((c) => c.matches("button, input") && !c.closest(".fb-pop") && !/^fb-(more|help)$/.test(c.dataset.testid!));

export interface BarReach {
  /** The controls seen, in order: those of the bar, then those of its "more" menu. */
  inline: string[];
  folded: string[];
  /** Controls and popups a pointer cannot get at, with the reason. */
  lost: string[];
}

/** Goes through every control of `bar`, opens the "more" menu for the ones in it, and opens each control that has a popup. */
export async function barReach(bar: HTMLElement): Promise<BarReach> {
  const out: BarReach = { inline: [], folded: [], lost: [] };
  const items = bar.querySelector(".fb-items")!;
  const more = () => byTestId("fb-more", bar);
  const popup = async (el: HTMLElement) => {
    if (el.getAttribute("aria-haspopup") !== "true" || (el as HTMLButtonElement).disabled) return;
    click(el);
    const pop = await waitFor(() => byTestId(`fb-pop-${name(el)}`, bar), `the popup of ${name(el)}`, 3000);
    await frames(2);
    if (!reachable(pop)) out.lost.push(`popup of ${name(el)}`);
    press("Escape", {}, document.body);
    await waitFor(() => !byTestId(`fb-pop-${name(el)}`, bar), `the popup of ${name(el)} to close`, 3000);
  };
  for (const el of controlsIn(items)) {
    out.inline.push(name(el));
    if (!reachable(el)) out.lost.push(name(el));
    else await popup(el);
  }
  const button = more();
  if (!button) return out;
  if (!reachable(button)) out.lost.push("more");
  click(button);
  const menu = await waitFor(() => byTestId("fb-more-pop", bar), "the more menu", 3000);
  await frames(2);
  for (const el of controlsIn(menu)) {
    out.folded.push(name(el));
    if (!reachable(el)) out.lost.push(`${name(el)} in the more menu`);
    else await popup(el);
  }
  if (byTestId("fb-more-pop", bar)) click(button);
  await waitFor(() => !byTestId("fb-more-pop", bar), "the more menu to close", 3000);
  return out;
}
