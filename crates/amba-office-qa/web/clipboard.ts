/** What the app puts on the clipboard, without touching the person's own. */
export interface Clip {
  text: string | null;
  html: string | null;
}

/**
 * Replaces the system clipboard's write calls with a recorder (the hidden QA window must not
 * touch the person's clipboard): what the app writes on ⌘C lands in the returned object.
 */
export function recordClipboard(): Clip {
  const clip: Clip = { text: null, html: null };
  const fake = {
    writeText: async (t: string) => void ((clip.text = t), (clip.html = null)),
    write: async (items: ClipboardItem[]) => {
      clip.text = clip.html = null;
      for (const it of items) {
        if (it.types.includes("text/plain")) clip.text = await (await it.getType("text/plain")).text();
        if (it.types.includes("text/html")) clip.html = await (await it.getType("text/html")).text();
      }
    },
    readText: async () => clip.text ?? "",
    read: async () => [],
  };
  Object.defineProperty(navigator, "clipboard", { value: fake, configurable: true });
  return clip;
}
