/**
 * Text without halves of characters. An emoji is two units of a JavaScript string; text cut
 * between them holds a half, which is no character: a host that reads the JSON of a call strictly
 * refuses the whole call, and every retry of it. So a half never leaves the page.
 */

// With `u` the range matches a lone half only, never one of a pair.
const HALF = /[\ud800-\udfff]/gu;

/** Whether `text` has no half. The engine's own test where there is one: older WebKit has none. */
function isWhole(text: string & { isWellFormed?: () => boolean }): boolean {
  return typeof text.isWellFormed === "function" ? text.isWellFormed() : text.search(HALF) < 0;
}

/** `text` without halves of characters; whole ones, joined ones too, stay. */
export function wholeText(text: string): string {
  return isWhole(text) ? text : text.replace(HALF, "");
}

/** The first `max` units of `text` at most, never ending in half a character. */
export function cutText(text: string, max: number): string {
  const high = text.charCodeAt(max - 1);
  const split = max > 0 && max < text.length && high >= 0xd800 && high <= 0xdbff && isLow(text.charCodeAt(max));
  return text.slice(0, split ? max - 1 : max);
}

const isLow = (unit: number) => unit >= 0xdc00 && unit <= 0xdfff;

/** `value` with every text in it whole, in arrays and plain objects too; the names of fields stay.
 * What has nothing to leave out is returned as it is, not copied. Byte arrays, buffers and other
 * objects of a class pass untouched and are never walked. */
export function wholeValue<T>(value: T): T {
  if (typeof value === "string") return wholeText(value) as T;
  if (Array.isArray(value)) {
    let out: unknown[] | null = null;
    for (let i = 0; i < value.length; i++) {
      const v = wholeValue(value[i]);
      if (!Object.is(v, value[i])) (out ??= value.slice())[i] = v;
    }
    return (out ?? value) as T;
  }
  if (typeof value !== "object" || value === null) return value;
  const proto = Object.getPrototypeOf(value);
  if (proto !== Object.prototype && proto !== null) return value;
  let out: Record<string, unknown> | null = null;
  for (const [k, was] of Object.entries(value)) {
    const v = wholeValue(was);
    if (!Object.is(v, was)) (out ??= { ...(value as Record<string, unknown>) })[k] = v;
  }
  return (out ?? value) as T;
}

/**
 * `calls` (the reads and writes a host supplies) with whole texts in every argument. It asks `calls`
 * each time, so a call the host has only at times is missing then here too. Pass it on as it is: a
 * spread of it is empty.
 *
 * It is the last guard, not a cleaner for an editor that counts places in its text: such an editor
 * takes a half out where the text comes in, together with the places after it.
 */
export function wholeCalls<T extends object>(calls: T): T {
  const made = new Map<PropertyKey, [from: unknown, to: unknown]>();
  // An object of its own as the target: one the host froze could not be answered for.
  return new Proxy(Object.create(calls) as T, {
    get(_, key) {
      const call = Reflect.get(calls, key, calls) as unknown;
      if (typeof call !== "function") return call;
      const known = made.get(key);
      if (known?.[0] === call) return known[1];
      const whole = (...args: unknown[]) => call.apply(calls, args.map(wholeValue));
      made.set(key, [call, whole]);
      return whole;
    },
  });
}
