/**
 * The formatting of a Word file's stories as plain lines, for QA checks that an edit and its undo
 * leave the file as it was: one line per `w:p` of `document.xml`, `footnotes.xml` and
 * `endnotes.xml` with its `w:pPr` (style, numbering, spacing, the mark's run properties) and its
 * runs as `rPr×characters` (adjacent runs with the same properties merged, so a run split by an
 * edit and joined again compares equal), plus `numbering.xml`. The parts are read from the file
 * on disk (`qa_zip_part`). Attributes are sorted, and `w:rsid*` attributes and `w:proofErr`
 * marks are dropped: Word churns them and they carry no formatting.
 *
 * `paraProps` and `propsDiff`: per paragraph its style, list (`numId`, `ilvl`, rendered
 * label by a small reference counter) and character styles, and the check that an action left them
 * as it intends.
 */
import { zipPart } from "./files";

const W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const STORIES = ["word/document.xml", "word/footnotes.xml", "word/endnotes.xml"];

/** `el` as a canonical string: name, sorted attributes without rsids, children (whitespace text dropped). */
function canon(el: Element): string {
  const attrs = Array.from(el.attributes)
    .filter((a) => !/^rsid/.test(a.localName) && a.prefix !== "xmlns" && a.name !== "xmlns")
    .map((a) => `${a.localName}=${a.value}`)
    .sort();
  const kids = Array.from(el.children)
    .filter((c) => c.localName !== "proofErr")
    .map(canon);
  return `${el.localName}${attrs.length ? `[${attrs.join(",")}]` : ""}${kids.length ? `{${kids.join("")}}` : ""}`;
}

const child = (el: Element | null | undefined, name: string) => (el ? Array.from(el.children).find((c) => c.namespaceURI === W && c.localName === name) ?? null : null);

/** The characters a run shows for comparison: text, tabs, breaks, and one per other content atom. */
function runChars(r: Element): number {
  let n = 0;
  for (const c of Array.from(r.children)) {
    if (c.localName === "rPr") continue;
    if (c.localName === "t" || c.localName === "delText" || c.localName === "instrText") n += Array.from(c.textContent ?? "").length;
    else n += 1;
  }
  return n;
}

/** One line per paragraph of `xml` (empty when the part is absent). */
export function paragraphFormats(xml: string | null): string[] {
  if (!xml) return [];
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  return Array.from(doc.getElementsByTagNameNS(W, "p")).map((p) => {
    const pPr = child(p, "pPr");
    const segs: Array<[string, number]> = [];
    for (const r of Array.from(p.getElementsByTagNameNS(W, "r"))) {
      // Runs of a paragraph nested in this one (a text box) belong to that paragraph's line.
      let owner = r.parentElement;
      while (owner && !(owner.namespaceURI === W && owner.localName === "p")) owner = owner.parentElement;
      if (owner !== p) continue;
      const n = runChars(r);
      if (!n) continue;
      const rPr = child(r, "rPr");
      const k = rPr ? canon(rPr) : "-";
      const last = segs[segs.length - 1];
      if (last && last[0] === k) last[1] += n;
      else segs.push([k, n]);
    }
    return `${pPr ? canon(pPr) : "pPr-"} | ${segs.map(([k, n]) => `${k}×${n}`).join(" ")}`;
  });
}

export interface WordFormats {
  /** `part#index: line` per paragraph, in story order. */
  paragraphs: string[];
  numbering: string;
}

/** The formatting of the file `abs` (see the module comment). */
export async function wordFormats(abs: string): Promise<WordFormats> {
  const paragraphs: string[] = [];
  for (const part of STORIES) {
    const lines = paragraphFormats(await zipPart(abs, part));
    lines.forEach((l, i) => paragraphs.push(`${part.slice(5, -4)}#${i}: ${l}`));
  }
  const num = await zipPart(abs, "word/numbering.xml");
  const numbering = num ? canon(new DOMParser().parseFromString(num, "application/xml").documentElement) : "";
  return { paragraphs, numbering };
}

/** Where `now` differs from `was` ("" when the formatting is the same): the first changed paragraph, both sides. */
export function formatDiff(was: WordFormats, now: WordFormats): string {
  if (was.numbering !== now.numbering) return "numbering.xml changed";
  const n = Math.max(was.paragraphs.length, now.paragraphs.length);
  for (let i = 0; i < n; i++) {
    const [a, b] = [was.paragraphs[i] ?? "(none)", now.paragraphs[i] ?? "(none)"];
    if (a === b) continue;
    const [pa, ra] = a.split(" | ");
    const [pb, rb] = b.split(" | ");
    const kind = pa !== pb ? "pPr" : ra !== rb ? "runs" : "?";
    let j = 0;
    while (j < a.length && a[j] === b[j]) j++;
    const cut = (s: string) => s.slice(Math.max(0, j - 40), j + 80);
    return `${kind} ${b.split(":")[0]}: now ${JSON.stringify(cut(b))} (was ${JSON.stringify(cut(a))})${was.paragraphs.length !== now.paragraphs.length ? `, ${now.paragraphs.length}/${was.paragraphs.length} paragraphs` : ""}`;
  }
  return "";
}

/* ---- Lists and styles: the invariants checked after every sweep action ---- */

/** What a paragraph says about its list and its styles, read from the file. */
export interface ParaProps {
  /** `part#index`, for messages. */
  at: string;
  /** `w:pStyle`, "" for Normal. */
  style: string;
  /** Effective list: the paragraph's own `w:numPr`, else its style's (through `w:basedOn`); "" when none. */
  numId: string;
  ilvl: string;
  /** The rendered label ("3.", "b)", "•", ...) by the reference counter below; "" outside a list. */
  label: string;
  /** The character styles (`w:rStyle`) of its runs, in order, without repeats. */
  rStyles: string;
}

const attr = (el: Element | null | undefined, name: string) => el?.getAttributeNS(W, name) ?? "";
const kids = (el: Element | null | undefined, name: string) => (el ? Array.from(el.children).filter((c) => c.namespaceURI === W && c.localName === name) : []);
const parse = (xml: string | null) => (xml ? new DOMParser().parseFromString(xml, "application/xml") : null);

/** A paragraph style's own numbering, looked up through its `basedOn` chain. */
function styleNumbering(styles: Document | null) {
  const byId = new Map<string, Element>();
  for (const s of Array.from(styles?.getElementsByTagNameNS(W, "style") ?? [])) byId.set(attr(s, "styleId"), s);
  return (id: string): { numId: string; ilvl: string } | null => {
    for (let k = 0, s = byId.get(id); s && k < 10; k++, s = byId.get(attr(child(s, "basedOn"), "val"))) {
      const numPr = child(child(s, "pPr") ?? s, "numPr");
      if (numPr) return { numId: attr(child(numPr, "numId"), "val"), ilvl: attr(child(numPr, "ilvl"), "val") };
    }
    return null;
  };
}

/** The ids of the paragraph styles that make their paragraphs list items. */
export async function numberedStyles(abs: string): Promise<Set<string>> {
  const styles = parse(await zipPart(abs, "word/styles.xml"));
  const find = styleNumbering(styles);
  return new Set(Array.from(styles?.getElementsByTagNameNS(W, "style") ?? []).map((s) => attr(s, "styleId")).filter((id) => find(id)?.numId));
}

const ROMAN: Array<[number, string]> = [[1000, "m"], [900, "cm"], [500, "d"], [400, "cd"], [100, "c"], [90, "xc"], [50, "l"], [40, "xl"], [10, "x"], [9, "ix"], [5, "v"], [4, "iv"], [1, "i"]];
function formatNumber(n: number, fmt: string): string {
  const letters = String.fromCharCode(97 + ((n - 1) % 26)).repeat(Math.floor((n - 1) / 26) + 1);
  switch (fmt) {
    case "lowerLetter": return letters;
    case "upperLetter": return letters.toUpperCase();
    case "lowerRoman":
    case "upperRoman": {
      let s = "";
      let r = n;
      for (const [v, t] of ROMAN) while (r >= v) { s += t; r -= v; }
      return fmt === "upperRoman" ? s.toUpperCase() : s;
    }
    case "decimalZero": return String(n).padStart(2, "0");
    default: return String(n);
  }
}

/**
 * A reference list counter, only for comparing a document with itself before and after an edit
 * (it is not Word's exact algorithm, and it is independent of the engine's own numbering, so a
 * label that moves here is a label that really moved): counters per `w:num`, `startOverride`
 * from `lvlOverride`, a deeper level restarts after a higher one, `%n` in `lvlText` shows level n.
 */
function labeller(numbering: Document | null) {
  const abstracts = new Map<string, Element>();
  for (const a of Array.from(numbering?.getElementsByTagNameNS(W, "abstractNum") ?? [])) abstracts.set(attr(a, "abstractNumId"), a);
  const nums = new Map<string, Element>();
  for (const n of Array.from(numbering?.getElementsByTagNameNS(W, "num") ?? [])) nums.set(attr(n, "numId"), n);
  const counters = new Map<string, number[]>();
  return (numId: string, ilvl: string): string => {
    const num = nums.get(numId);
    const abs = num ? abstracts.get(attr(child(num, "abstractNumId"), "val")) : undefined;
    if (!num || !abs) return "";
    const lvl = Number(ilvl) || 0;
    const level = (i: number) => kids(abs, "lvl").find((l) => attr(l, "ilvl") === String(i)) ?? null;
    const start = (i: number) => {
      const over = kids(num, "lvlOverride").find((o) => attr(o, "ilvl") === String(i));
      return Number((over && attr(child(over, "startOverride"), "val")) || attr(child(level(i), "start"), "val") || 1);
    };
    const c = counters.get(numId) ?? [];
    counters.set(numId, c);
    c[lvl] = c[lvl] === undefined ? start(lvl) : c[lvl] + 1;
    c.length = lvl + 1;
    const cur = level(lvl);
    const text = attr(child(cur, "lvlText"), "val");
    if (attr(child(cur, "numFmt"), "val") === "bullet") return text || "•";
    return text.replace(/%([1-9])/g, (_, d: string) => {
      const i = Number(d) - 1;
      if (c[i] === undefined) c[i] = start(i);
      return formatNumber(c[i], attr(child(level(i), "numFmt"), "val"));
    });
  };
}

/** The list and style properties of every paragraph of the file `abs` (the body, then the notes), in order. `part` reads a part of the file. */
export async function paraProps(abs: string, part: typeof zipPart = zipPart): Promise<ParaProps[]> {
  const numbering = parse(await part(abs, "word/numbering.xml"));
  const styleNum = styleNumbering(parse(await part(abs, "word/styles.xml")));
  const labelOf = labeller(numbering);
  const out: ParaProps[] = [];
  for (const story of STORIES) {
    const doc = parse(await part(abs, story));
    Array.from(doc?.getElementsByTagNameNS(W, "p") ?? []).forEach((p, i) => {
      const pPr = child(p, "pPr");
      const style = attr(child(pPr, "pStyle"), "val");
      const own = pPr ? child(pPr, "numPr") : null;
      let numId = own ? attr(child(own, "numId"), "val") : "";
      let ilvl = own ? attr(child(own, "ilvl"), "val") : "";
      if (!own) {
        const s = styleNum(style);
        numId = s?.numId ?? "";
        ilvl = s?.ilvl ?? "";
      }
      if (numId === "0") numId = "";
      const rStyles = Array.from(new Set(Array.from(p.getElementsByTagNameNS(W, "rStyle")).map((e) => attr(e, "val")))).join(",");
      out.push({ at: `${story.slice(5, -4)}#${i}`, style, numId, ilvl: numId ? ilvl || "0" : "", label: numId ? labelOf(numId, ilvl) : "", rStyles });
    });
  }
  return out;
}

/** What an action is meant to do to the paragraph list: nothing, split one paragraph in two, or join one into the one before. */
export type Intent = "same" | "split" | "join";

const sameShape = (a: ParaProps, b: ParaProps) => a.numId === b.numId && a.ilvl === b.ilvl && a.style === b.style;

/**
 * Why `now` breaks the invariants against `was` for `intent`, or "". The cause leads the message:
 * `list-numPr` (numId or ilvl changed), `list-label` (the rendered label moved), `style-id`
 * (paragraph or character style changed), `paragraph-count`. After a split or a join the labels
 * after the edit renumber on purpose and are not compared.
 */
export function propsDiff(was: ParaProps[], now: ParaProps[], intent: Intent): string {
  const show = (p: ParaProps | undefined) => (p ? `${p.at} style=${p.style || "-"} list=${p.numId ? `${p.numId}/${p.ilvl} "${p.label}"` : "-"} rStyles=${p.rStyles || "-"}` : "(none)");
  const cause = (a: ParaProps, b: ParaProps, labels: boolean) =>
    a.numId !== b.numId || a.ilvl !== b.ilvl ? "list-numPr" : labels && a.label !== b.label ? "list-label" : a.style !== b.style ? "style-id" : "";
  if (intent === "same") {
    if (was.length !== now.length) return `paragraph-count: ${now.length}/${was.length}`;
    for (let i = 0; i < was.length; i++) {
      const c = cause(was[i], now[i], true) || (was[i].rStyles !== now[i].rStyles ? "style-id" : "");
      if (c) return `${c}: now ${show(now[i])} (was ${show(was[i])})`;
    }
    return "";
  }
  // Split: now has one more paragraph, the copy of its predecessor at k. Join: was has the extra one at k.
  const [long, short] = intent === "split" ? [now, was] : [was, now];
  if (long.length !== short.length + 1) return `paragraph-count: ${now.length}/${was.length}`;
  let first = "";
  for (let k = 1; k < long.length; k++) {
    const rest = [...long.slice(0, k), ...long.slice(k + 1)];
    if (!short.every((p, i) => sameShape(p, rest[i])) || (intent === "split" && !sameShape(long[k], long[k - 1]))) continue;
    const bad = short.findIndex((p, i) => i < k && p.label !== rest[i].label);
    if (bad < 0) return "";
    first ||= `list-label: now ${show(now[bad])} (was ${show(was[bad])})`;
  }
  if (first) return first;
  const i = Math.max(0, long.findIndex((p, k) => !short[k] || !sameShape(p, short[k])));
  const c = was[i] && now[i] ? cause(was[i], now[i], false) : "";
  return `${c || "list-numPr"}: now ${show(now[i])} (was ${show(was[i])})`;
}
