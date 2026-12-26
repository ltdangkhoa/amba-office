import type { FormatControl } from "../format-bar";

/** A size as code writes it (`10.5`), with the `decimal` sign of the person. */
export const shownSize = (size: string, decimal: string): string => size.replace(".", decimal);

/** The label of a menu entry that is a number alone, as those of the line spacing. */
const NUMBER = /^\d+\.\d+$/;

/** `controls` with the sizes of their number boxes and the numbers in their menus as the person writes them. The actions read `10,5` and `10.5`. */
export const withShownSizes = (controls: FormatControl[], decimal: string): FormatControl[] =>
  controls.map((c) => {
    if (c.kind === "select" && c.numeric) return { ...c, value: shownSize(c.value, decimal), options: c.options.map((o) => ({ ...o, value: shownSize(o.value, decimal), label: shownSize(o.label, decimal) })) };
    if (c.kind === "menu" && c.options.some((o) => NUMBER.test(o.label))) return { ...c, options: c.options.map((o) => (NUMBER.test(o.label) ? { ...o, label: shownSize(o.label, decimal) } : o)) };
    return c;
  });
