/** The part of the window an element can be seen in: every ancestor that hides its overflow cuts it off. */
export function clipOf(el: Element): { left: number; right: number; bottom: number } {
  let [left, right, bottom] = [0, window.innerWidth, window.innerHeight];
  for (let a = el.parentElement; a; a = a.parentElement) {
    if (getComputedStyle(a).overflowX === "visible") continue;
    const r = a.getBoundingClientRect();
    if (r.width) [left, right, bottom] = [Math.max(left, r.left), Math.min(right, r.right), Math.min(bottom, r.bottom)];
  }
  return { left, right, bottom };
}
