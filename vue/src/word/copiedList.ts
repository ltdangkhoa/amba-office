/**
 * A list copied out of a document has its numbers and dots in the clipboard's text, for other programs have
 * only that. Pasted into a document it is the text alone, or an item would read "2. 2. …". The clipboard's
 * text is all that a paste sees, so a copy leaves a mark beside it, for every window: a checksum of the text
 * and how long the number of each line is. No text is in it. Any other text is pasted as it stands.
 * The same mark tells a copy that ends with a paragraph's end from the line break other programs put behind any text.
 */

/** Line ends and the form of accented letters may change on the clipboard's way: neither counts. */
const plain = (text: string) => text.replace(/\r\n?/g, "\n").normalize("NFD");

/** 53 bits (cyrb53): a paste cannot wait for the browser's own digests. */
function checksum(text: string): string {
  let [a, b] = [0xdeadbeef, 0x41c6ce57];
  for (let i = 0; i < text.length; i++) {
    const c = text.charCodeAt(i);
    a = Math.imul(a ^ c, 2654435761);
    b = Math.imul(b ^ c, 1597334677);
  }
  a = Math.imul(a ^ (a >>> 16), 2246822507) ^ Math.imul(b ^ (b >>> 13), 3266489909);
  b = Math.imul(b ^ (b >>> 16), 2246822507) ^ Math.imul(a ^ (a >>> 13), 3266489909);
  return (4294967296 * (2097151 & b) + (a >>> 0)).toString(36);
}

/** What a copy of `text` leaves; `numbers`: what stands before the text of each line. "" when nothing does and the text does
 * not end with a paragraph's end, which only a copy of ours means (`ownCopy`). */
export function markOf(text: string, numbers: string[]): string {
  return numbers.some(Boolean) || text.endsWith("\n") ? JSON.stringify({ sum: checksum(plain(text)), numbers: numbers.map((n) => plain(n).length) }) : "";
}

/** `line` without its first `length` characters, counted as in `plain`. */
function cut(line: string, length: number): string {
  let at = 0;
  for (const ch of line) {
    if (length <= 0) break;
    length -= ch.normalize("NFD").length;
    at += ch.length;
  }
  return line.slice(at);
}

/** Whether `mark` is that of `text`. */
export function ownCopy(text: string, mark: string | null): boolean {
  if (!mark) return false;
  try {
    return (JSON.parse(mark) as { sum?: unknown } | null)?.sum === checksum(plain(text));
  } catch {
    return false;
  }
}

/** The clipboard's text without the numbers of the list that `mark` is of; any other text as it is. */
export function withoutNumbers(text: string, mark: string | null): string {
  if (!mark) return text;
  try {
    const { sum, numbers } = JSON.parse(mark) as { sum?: unknown; numbers?: unknown };
    if (!Array.isArray(numbers) || sum !== checksum(plain(text))) return text;
    return text.replace(/\r\n?/g, "\n").split("\n").map((l, i) => cut(l, Number(numbers[i]) || 0)).join("\n");
  } catch {
    return text;
  }
}
