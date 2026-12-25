import type { FormatControl } from "../format-bar";

/** A size as code writes it (`10.5`), with the `decimal` sign of the person. */
export const shownSize = (size: string, decimal: string): string => size.replace(".", decimal);

/** `controls` with the sizes of their number boxes as the person writes them. The actions read `10,5` and `10.5`. */
export const withShownSizes = (controls: FormatControl[], decimal: string): FormatControl[] =>
  controls.map((c) =>
    c.kind === "select" && c.numeric ? { ...c, value: shownSize(c.value, decimal), options: c.options.map((o) => ({ ...o, value: shownSize(o.value, decimal), label: shownSize(o.label, decimal) })) } : c,
  );
