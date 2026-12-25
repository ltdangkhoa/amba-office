/** `text` folded (lower case, one space per whitespace run) and, per folded char, its index in `text`. */
export function foldWithMap(text: string): { folded: string; map: number[] } {
  let folded = "";
  const map: number[] = [];
  let space = false;
  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    if (/\s/.test(ch)) {
      if (!space && folded.length > 0) {
        folded += " ";
        map.push(i);
      }
      space = true;
      continue;
    }
    space = false;
    const low = ch.toLowerCase();
    folded += low.length === 1 ? low : ch;
    map.push(i);
  }
  return { folded, map };
}
