import { type ClassValue, clsx } from "clsx";
import { extendTailwindMerge } from "tailwind-merge";

const PREFIX = "ao:";
const merge = extendTailwindMerge({ prefix: "ao" });

/**
 * Joins class values and resolves Tailwind conflicts. The package's own utilities carry the
 * `ao:` prefix; a host's unprefixed utility (`z-[60]`, `h-6`) is compared as if it were
 * prefixed, so it replaces the package default it conflicts with, whatever the order of the two
 * style sheets. Classes that are not Tailwind utilities pass through unchanged.
 */
export function cn(...inputs: ClassValue[]): string {
  const host = new Map<string, string>();
  const tokens = clsx(inputs)
    .split(/\s+/)
    .filter(Boolean)
    .map((token) => {
      if (token.startsWith(PREFIX)) return token;
      const prefixed = PREFIX + token;
      host.set(prefixed, token);
      return prefixed;
    });
  return merge(tokens.join(" "))
    .split(" ")
    .filter(Boolean)
    .map((token) => host.get(token) ?? token)
    .join(" ");
}
