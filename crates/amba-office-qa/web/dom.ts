/**
 * DOM driving for the in-app QA runner: waits, pointer clicks and drags at element
 * or client coordinates, and keys, all as DOM events the app's own handlers receive.
 * Synthetic events reach the page's listeners exactly as user input does, but never the native
 * menu bar: shortcuts the app handles in the page (⌘B, ⌘Z) work; a native menu item does not.
 */

export const sleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

/** Polls `fn` until it returns a truthy value; throws `what` after `timeout` ms. */
export async function waitFor<T>(fn: () => T | null | undefined | false | Promise<T | null | undefined | false>, what: string, timeout = 10_000): Promise<T> {
  const until = Date.now() + timeout;
  let last: unknown = null;
  for (;;) {
    try {
      const v = await fn();
      if (v) return v;
    } catch (e) {
      last = e;
    }
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}${last ? ` (${String(last)})` : ""}`);
    await sleep(60);
  }
}

/** Two animation frames: the page has painted what the last event changed. */
export function frames(n = 2): Promise<void> {
  return new Promise((r) => {
    const tick = (k: number) => (k <= 0 ? r() : requestAnimationFrame(() => tick(k - 1)));
    tick(n);
  });
}

export const byTestId = (id: string, root: ParentNode = document) => root.querySelector<HTMLElement>(`[data-testid="${id}"]`);

export function testId(id: string, root: ParentNode = document, timeout = 10_000): Promise<HTMLElement> {
  return waitFor(() => byTestId(id, root), `[data-testid=${id}]`, timeout);
}

interface Mods {
  meta?: boolean;
  shift?: boolean;
  alt?: boolean;
  ctrl?: boolean;
}

function center(el: Element): { x: number; y: number } {
  const r = el.getBoundingClientRect();
  return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
}

function pointer(type: string, target: EventTarget, x: number, y: number, m: Mods = {}, buttons = 1) {
  const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons, pointerId: 1, pointerType: "mouse", isPrimary: true, metaKey: !!m.meta, shiftKey: !!m.shift, altKey: !!m.alt, ctrlKey: !!m.ctrl };
  const Ctor = type.startsWith("pointer") && typeof PointerEvent !== "undefined" ? PointerEvent : MouseEvent;
  return target.dispatchEvent(new Ctor(type, init));
}

/** Opens the toolbar tab `el` is in, when another one is open or the commands are folded away. */
export function openTabOf(el: Element): boolean {
  const panel = el.closest("[data-tool-tab]");
  if (!panel?.closest("[hidden]")) return false;
  const tab = document.getElementById(panel.getAttribute("aria-labelledby") ?? "");
  if (tab) click(tab);
  return !!tab;
}

/** A left click at the element's centre: pointerdown, mousedown, pointerup, mouseup, click. A command in a toolbar tab that is not open: that tab first. */
export function click(el: Element, m: Mods = {}) {
  openTabOf(el);
  const { x, y } = center(el);
  clickAt(x, y, m, el);
}

/** A left click at client (x, y) on the element there (or `target`). */
export function clickAt(x: number, y: number, m: Mods = {}, target?: Element) {
  const t = target ?? document.elementFromPoint(x, y) ?? document.body;
  pointer("pointerdown", t, x, y, m);
  pointer("mousedown", t, x, y, m);
  // Bubbles up to window, where the grid and the format painter listen.
  pointer("pointerup", t, x, y, m, 0);
  pointer("mouseup", t, x, y, m, 0);
  pointer("click", t, x, y, m, 0);
}

/** A pointer drag from (x0, y0) to (x1, y1) in `steps` moves; the grid listens on window. */
export async function drag(target: Element, x0: number, y0: number, x1: number, y1: number, steps = 6) {
  pointer("pointerdown", target, x0, y0);
  pointer("mousedown", target, x0, y0);
  for (let i = 1; i <= steps; i++) {
    const x = x0 + ((x1 - x0) * i) / steps;
    const y = y0 + ((y1 - y0) * i) / steps;
    pointer("pointermove", window, x, y);
    await frames(1);
  }
  pointer("pointerup", window, x1, y1, {}, 0);
  pointer("mouseup", target, x1, y1, {}, 0);
}

const CODES: Record<string, string> = { "]": "BracketRight", "}": "BracketRight", "[": "BracketLeft", "{": "BracketLeft", " ": "Space", Enter: "Enter", Escape: "Escape", Tab: "Tab", Home: "Home", End: "End" };

/** keydown + keyup of `key` on `target` (the focused element by default). */
export function press(key: string, m: Mods = {}, target: EventTarget = document.activeElement ?? document.body) {
  const code = CODES[key] ?? (key.startsWith("Arrow") ? key : /^[a-z]$/i.test(key) ? `Key${key.toUpperCase()}` : /^\d$/.test(key) ? `Digit${key}` : key);
  const init = { key, code, bubbles: true, cancelable: true, composed: true, metaKey: !!m.meta, shiftKey: !!m.shift, altKey: !!m.alt, ctrlKey: !!m.ctrl };
  target.dispatchEvent(new KeyboardEvent("keydown", init));
  target.dispatchEvent(new KeyboardEvent("keyup", init));
}

/** Types into an input as the user would and commits it with Enter/change. */
export function typeInto(input: HTMLInputElement, text: string) {
  input.focus();
  input.value = text;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  input.dispatchEvent(new Event("change", { bubbles: true }));
}

/** The first element matching `selector` whose text contains `text`. */
export function withText(selector: string, text: string, root: ParentNode = document): HTMLElement | null {
  return Array.from(root.querySelectorAll<HTMLElement>(selector)).find((e) => (e.textContent ?? "").includes(text)) ?? null;
}
