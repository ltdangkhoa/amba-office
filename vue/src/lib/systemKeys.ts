/**
 * Keys in texts. A text names a key once, with the Mac's signs: "⌘Z undoes". A person on another system
 * reads "Ctrl+Z undoes".
 */
import { modKey } from "../format-bar/formatBar";

const NAMES = [["⌃", "Ctrl"], ["⌘", "Ctrl"], ["⌥", "Alt"], ["⇧", "Shift"]] as const;
const SIGN = /[⌃⌥⇧⌘]/;
/** The signs, and whether a key follows them: "⌘Z", "⌘+", but not "⌘-click" or "hold ⌥ to copy". */
const KEYS = /([⌃⌥⇧⌘]+)(-(?=\p{L})|[A-Za-z0-9+\-−=[\]←↑→↓↵⇥])?/gu;

/** `text` with its keys as this person's system names them. */
export function systemKeys(text: string): string {
  if (!SIGN.test(text) || modKey() === "⌘") return text;
  // Redo has its own key there.
  return text.replace(/(⌘⇧|⇧⌘)Z/g, "Ctrl+Y").replace(KEYS, (_, signs: string, next = "", at: number, all: string) => {
    const names = [...new Set(NAMES.filter(([sign]) => signs.includes(sign)).map(([, name]) => name))].join("+");
    const joined = next === "-" && /^\p{L}/u.test(all.slice(at + signs.length + 1));
    return next && !joined ? `${names}+${next}` : names + next;
  });
}

/** `port` whose texts name the keys of this system, also those of a host with texts of its own. */
export function withSystemKeys<P extends { t: (key: never, params?: Record<string, string | number>) => string }>(port: P): P {
  const t = (key: never, params?: Record<string, string | number>) => {
    const text = port.t(key, params);
    // A sign in what the person wrote is theirs.
    return Object.values(params ?? {}).some((v) => SIGN.test(String(v))) ? text : systemKeys(text);
  };
  return Object.create(port, { t: { value: t, enumerable: true } }) as P;
}
