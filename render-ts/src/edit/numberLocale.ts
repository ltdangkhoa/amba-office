/**
 * Part of amba-office-render (the source of this module).
 *
 * The signs a person writes numbers and dates with, beside their language. The host decides them (a
 * setting, the machine's region) and gives the same object to the engine and to the page; nothing here
 * derives them from the language, but for a host that passes a language alone.
 *
 * `readTyped` reads a typed number as `numfmt::read_input` of the engine does. Both read the cases of
 * `tests/fixtures/typed_numbers.json`: a rule that changes here changes there in the same commit.
 */

/** The engine's `numfmt::NumberLocale`, as it goes over the wire. */
export interface NumberLocale {
  /** The decimal sign, `.` or `,`; any other is `.`. */
  readonly decimal: string;
  /** The sign between thousands: `.`, `,`, an apostrophe or a space; empty, null or the decimal sign: no grouping. */
  readonly group: string | null;
  readonly dateOrder: "dmy" | "mdy" | "ymd";
  /** The sign between the parts of a short date: `/`, `-` or `.`; any other is `/`. */
  readonly dateSep: string;
}

/**
 * How a person reads and writes: a language (`"vi"`, `"en-US"`), which has the signs of Vietnamese or
 * else of US English, or a language with the signs of the person. It goes to the host's transport as it
 * is, and the engine's `numfmt::Locale` reads both forms from JSON.
 */
export type OfficeLocale = string | { readonly language: string; readonly numbers: NumberLocale };

export const NUMBERS_EN_US: NumberLocale = { decimal: ".", group: ",", dateOrder: "mdy", dateSep: "/" };
export const NUMBERS_VI_VN: NumberLocale = { decimal: ",", group: ".", dateOrder: "dmy", dateSep: "/" };

/** The language tag of `locale`. */
export const languageOf = (locale: OfficeLocale): string => (typeof locale === "string" ? locale : locale.language);

/** The signs of `locale`; those that cannot be told apart are left out, as the engine does. */
export function numbersOf(locale: OfficeLocale | undefined): NumberLocale {
  if (typeof locale !== "object") return /^vi([-_]|$)/i.test((locale ?? "").trim()) ? NUMBERS_VI_VN : NUMBERS_EN_US;
  const n = locale.numbers;
  const decimal = n.decimal.startsWith(",") ? "," : ".";
  const g = (n.group ?? "").charAt(0);
  const group = g !== decimal && /^[.,' ]$/.test(plainSigns(g)) ? g : "";
  const sep = n.dateSep.trim().charAt(0);
  return { decimal, group, dateOrder: n.dateOrder, dateSep: sep === "-" || sep === "." ? sep : "/" };
}

/** Whether both write numbers and dates alike. */
export const sameNumbers = (a: NumberLocale, b: NumberLocale): boolean =>
  a.decimal === b.decimal && (a.group ?? "") === (b.group ?? "") && a.dateOrder === b.dateOrder && a.dateSep === b.dateSep;

/** `text` with all spaces between digits as one sign, and both apostrophes as one. */
const plainSigns = (text: string) =>
  text
    .replace(/[\u00a0\u202f\u2009]/g, " ")
    .replace(/’/g, "'")
    .replace(/\u2212/g, "-");

/** The number format code of the short date: `dd/mm/yyyy`, `m/d/yyyy`, `yyyy-mm-dd` and so on. */
export function shortDateOf(n: NumberLocale): string {
  const parts = { dmy: ["dd", "mm", "yyyy"], mdy: ["m", "d", "yyyy"], ymd: ["yyyy", "mm", "dd"] }[n.dateOrder];
  return parts.join(n.dateSep);
}

/** `value` in all its digits, not grouped: what an editor shows, and `readTyped` reads back. */
export const plainNumberText = (value: number, n: NumberLocale): string => String(value).replace(".", n.decimal);

/** `value` grouped, with at most ten decimals. A language alone writes it its own way (`Intl`). */
export function groupedNumberText(value: number, locale: OfficeLocale): string {
  const options = { maximumFractionDigits: 10, useGrouping: true };
  if (typeof locale === "string") return new Intl.NumberFormat(locale, options).format(value);
  const n = numbersOf(locale);
  return new Intl.NumberFormat("en-US", options).format(value).replace(/[.,]/g, (c) => (c === "." ? n.decimal : (n.group ?? "")));
}

/** Digits in groups of three, the first of which does not start with 0 (`012,345` is a code). */
function grouped(s: string, sep: string, min = 1): boolean {
  const [first, ...rest] = s.split(sep);
  return /^[1-9]\d{0,2}$/.test(first) && rest.length >= min && rest.every((p) => /^\d{3}$/.test(p));
}

const finite = (text: string): number | null => (Number.isFinite(Number(text)) ? Number(text) : null);

/** Digits without groups: `12`, `-12,5`, `,5`, `1,5e3`, `12,5%`. */
function plain(t: string, decimal: string): number | null {
  if (decimal !== "." && t.includes(".")) return null;
  const s = t.replace(decimal, ".");
  const m = /^([+-]?(?:\d+\.?\d*|\.\d+))(?:(e[+-]?\d+)|\s*(%))?$/i.exec(s);
  if (!m) return null;
  return finite(m[3] ? `${m[1]}e-2` : m[1] + (m[2] ?? ""));
}

type Body = { int: string; frac?: string };

/** The body as the signs `n` read it. */
function ownBody(body: string, paren: boolean, n: NumberLocale): Body | null {
  const at = body.indexOf(n.decimal);
  const int = at < 0 ? body : body.slice(0, at);
  const frac = at < 0 ? undefined : body.slice(at + 1);
  const group = plainSigns(n.group ?? "");
  if (group && grouped(int, group)) return { int: int.split(group).join(""), frac };
  // `(12.5)` was always a text.
  if (frac !== undefined ? n.decimal === "." : !paren) return null;
  return { int, frac };
}

/** The body by its own look, whatever the signs. */
function foreignBody(body: string, paren: boolean, n: NumberLocale): Body | null {
  const split = (sep: string): [string, string | undefined] => {
    const at = body.indexOf(sep);
    return at < 0 ? [body, undefined] : [body.slice(0, at), body.slice(at + 1)];
  };
  const [en, enFrac] = split(".");
  if (grouped(en, ",")) return { int: en.replace(/,/g, ""), frac: enFrac };
  const comma = n.decimal === ",";
  const [eu, euFrac] = split(",");
  if (grouped(eu, ".", euFrac !== undefined && comma ? 1 : 2)) return { int: eu.replace(/\./g, ""), frac: euFrac };
  if (euFrac !== undefined) return comma && /^(0|[1-9]\d*)$/.test(eu) ? { int: eu, frac: euFrac } : null;
  return paren ? { int: body } : null;
}

/** A number in parentheses, with a minus or a percent sign; `read` reads what is left. */
function marked(t: string, read: (body: string, paren: boolean) => Body | null): number | null {
  const paren = t.startsWith("(") && t.endsWith(")") && t.length > 1;
  let body = paren ? t.slice(1, -1).trim() : t;
  const percent = body.endsWith("%");
  if (percent) body = body.replace(/%+$/, "").trimEnd();
  const minus = body.startsWith("-");
  if (minus) body = body.slice(1);
  const b = read(body, paren);
  if (!b || !/^\d+$/.test(b.int) || (b.frac !== undefined && !/^\d+$/.test(b.frac))) return null;
  const value = finite(`${b.int}.${b.frac ?? "0"}${percent ? "e-2" : ""}`);
  return value !== null && paren !== minus ? -value : value;
}

/**
 * The number a person types with `text`, or null: a text, a date, a time, or an amount with a currency
 * mark (the host reads these). The signs `n` count strictly. Only where they give no number, a text that
 * is one in one single way still is it (`12.5` and `1,234,567` in Vietnamese); `1,234` where a comma is
 * neither sign can be two numbers a factor of 1000 apart, and is none.
 */
export function readTyped(text: string, n: NumberLocale): number | null {
  const t = plainSigns(text.trim());
  const own = plain(t, n.decimal) ?? marked(t, (b, paren) => ownBody(b, paren, n));
  if (own !== null) return own;
  const body = t.replace(/^\D+|\D+$/g, "");
  if ([".", ","].some((c) => grouped(body, c) && !grouped(body, c, 2))) return null;
  return plain(t, ".") ?? marked(t, (b, paren) => foreignBody(b, paren, n));
}
