/**
 * Part of amba-office-render (the source of this module).
 *
 * Whether the system clipboard still holds the grid's own copy, known without reading it.
 * In WKWebView `navigator.clipboard.read()` needs the native Paste callout, so the
 * menu's paste of the grid's own copy serves it from memory instead.
 *
 * Strict rule: a generation counter bumps on every clipboard change the page can see — any
 * `copy` / `cut` event in the document, any `navigator.clipboard.write` / `writeText` call
 * that is not the grid's own write, and every window blur (another app may copy while the host
 * is in the background). The grid's copy is current only while no bump happened since it was
 * made; otherwise the paste reads the clipboard as before, so a later external copy always wins.
 *
 * A clipboard may refuse the copy, or take it late. Until it has it (`clipboardLacksCopy`), what it
 * holds in place of it is older than the copy, and a paste takes the copy (`copyBeatsClipboard`).
 *
 * The state (generation counters, the patched `Clipboard` prototype) is module-level, so it is
 * per JS realm: every grid in one page or webview shares it, which matches the one system
 * clipboard they share.
 */

let generation = 0;
let gridGeneration = -1;
let ownWrites = 0;
let installed = false;
let trusted = true;
/** What the clipboard holds in place of the grid's copy: a text, null when not known, undefined when it has the copy. */
let instead: string | null | undefined;

/** Something else may have changed the clipboard. */
export function clipboardChanged() {
  generation++;
}

/** Another number once something may have changed the clipboard: whether that was so while a copy was made. */
export function clipboardGeneration(): number {
  install(); // Changes count from the first question on.
  return generation;
}

function install() {
  if (installed || typeof window === "undefined" || typeof document === "undefined") return;
  installed = true;
  document.addEventListener("copy", clipboardChanged, true);
  document.addEventListener("cut", clipboardChanged, true);
  window.addEventListener("blur", clipboardChanged);
  // Patched on the prototype, so every writer in the app is seen (and test doubles stay as they are).
  const proto = typeof Clipboard !== "undefined" ? (Clipboard.prototype as unknown as Record<string, unknown>) : undefined;
  if (!proto) return;
  for (const name of ["write", "writeText"]) {
    const orig = proto[name];
    if (typeof orig !== "function") continue;
    const wrapped = function (this: unknown, ...args: unknown[]) {
      if (ownWrites === 0) clipboardChanged();
      return (orig as (...a: unknown[]) => Promise<void>).apply(this, args);
    };
    try {
      Object.defineProperty(proto, name, { value: wrapped, configurable: true, writable: true });
    } catch {
      // A frozen prototype: other in-app writes stay unseen, so never trust the copy.
      trusted = false;
    }
  }
}

/** The grid just made its own copy, and the clipboard has it unless `clipboardLacksCopy` says otherwise. */
export function markGridCopy() {
  install();
  generation++;
  gridGeneration = generation;
  instead = undefined;
}

/**
 * The clipboard does not have the grid's copy (yet): it still holds `text`, null when that is not
 * known. Nothing is taken from it once something else may have changed the clipboard.
 */
export function clipboardLacksCopy(text: string | null = null) {
  if (gridCopyIsCurrent()) instead = text;
}

/** The clipboard has the grid's copy after all. */
export function clipboardTookCopy() {
  instead = undefined;
}

/** Whether what the clipboard holds in place of the grid's copy is still to be learned. */
export function clipboardTextWanted(): boolean {
  return instead === null && gridCopyIsCurrent();
}

/**
 * Whether the grid's copy is newer than `text`, which the clipboard holds and which is not the copy's.
 * What the clipboard held when it did not take the copy is older, whatever the page saw since; any
 * other text is newer. Not known what it held: as far as the page can see (`gridCopyIsCurrent`).
 */
export function copyBeatsClipboard(text: string | null, same: (a: string, b: string) => boolean): boolean {
  if (instead === undefined) return false;
  return instead && text ? same(instead, text) : gridCopyIsCurrent();
}

/** Calls the grid's own clipboard write (one call of the clipboard, made at once) without counting it as a change. */
export async function gridWrite<T>(write: () => Promise<T>): Promise<T> {
  install();
  ownWrites++;
  try {
    // Not awaited: another write of the page while this one is answered does count.
    return write();
  } finally {
    ownWrites--;
  }
}

/** True while nothing else can have touched the clipboard since the grid's copy. */
export function gridCopyIsCurrent(): boolean {
  return installed && trusted && gridGeneration === generation;
}
