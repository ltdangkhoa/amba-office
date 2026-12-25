/**
 * QA-only probe, injected before the app's own module by the QA Vite server: records
 * every `wheel`, `mousewheel` and `touch*` listener added without `passive: true`. WebKit has to
 * ask the main thread before it may scroll over such a listener's element (or the whole page
 * for window/document listeners), which delays the start of a scroll.
 *
 * The element and the listener are held weakly (MEM-LEAK-3): Vue never removes a template
 * listener (`@wheel`) when it unmounts a component, so a strong entry kept every closed viewer
 * (its listener closes over the component) alive and made the memory checks fail on QA only.
 */
interface Weak<T extends object> {
  deref(): T | undefined;
}
const WeakRefCtor = (globalThis as unknown as { WeakRef: new <T extends object>(t: T) => Weak<T> }).WeakRef;
type Entry = { type: string; target: string; passive: boolean | undefined; stack: string; el: Weak<EventTarget>; fn: Weak<object> | null };

const WATCH = new Set(["wheel", "mousewheel", "touchstart", "touchmove"]);
const found: Entry[] = [];
(window as unknown as { __qaBlockingListeners?: Entry[] }).__qaBlockingListeners = found;

function describe(t: EventTarget): string {
  if (t === window) return "window";
  if (t === document) return "document";
  if (t instanceof Element) return `${t.tagName.toLowerCase()}${t.id ? `#${t.id}` : ""}${t.className && typeof t.className === "string" ? `.${t.className.trim().split(/\s+/).slice(0, 3).join(".")}` : ""}${t.getAttribute("data-testid") ? `[${t.getAttribute("data-testid")}]` : ""}`;
  return Object.prototype.toString.call(t);
}

const add = EventTarget.prototype.addEventListener;
EventTarget.prototype.addEventListener = function (this: EventTarget, type: string, fn: EventListenerOrEventListenerObject | null, opts?: boolean | AddEventListenerOptions) {
  if (WATCH.has(type)) {
    const passive = typeof opts === "object" && opts ? opts.passive : undefined;
    if (passive !== true) found.push({ type, target: describe(this), passive, el: new WeakRefCtor(this), fn: fn ? new WeakRefCtor(fn) : null, stack: (new Error().stack ?? "").split("\n").slice(1, 5).join(" | ") });
  }
  return add.call(this, type, fn, opts);
};

const remove = EventTarget.prototype.removeEventListener;
EventTarget.prototype.removeEventListener = function (this: EventTarget, type: string, fn: EventListenerOrEventListenerObject | null, opts?: boolean | EventListenerOptions) {
  if (WATCH.has(type)) {
    const i = found.findIndex((e) => e.el.deref() === this && e.type === type && (e.fn?.deref() ?? null) === fn);
    if (i >= 0) found.splice(i, 1);
    // Entries whose element was collected go too.
    for (let k = found.length - 1; k >= 0; k--) if (!found[k].el.deref()) found.splice(k, 1);
  }
  return remove.call(this, type, fn, opts);
};

/** The blocking listeners still attached (elements still in the page), for the report. */
export function blockingListeners(): Array<{ type: string; target: string; passive: boolean | undefined; stack: string; shown: boolean }> {
  return found
    .map((e) => ({ e, el: e.el.deref() }))
    .filter((x): x is { e: Entry; el: EventTarget } => !!x.el && (!(x.el instanceof Element) || x.el.isConnected))
    .map(({ e, el }) => ({ type: e.type, target: describe(el), passive: e.passive, stack: e.stack, shown: !(el instanceof HTMLElement) || el.offsetParent !== null }));
}
(window as unknown as { __qaBlockingListenersNow?: () => unknown }).__qaBlockingListenersNow = blockingListeners;
