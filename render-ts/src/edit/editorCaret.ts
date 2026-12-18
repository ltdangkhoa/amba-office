/**
 * Part of amba-office-render (the source of this module).
 *
 * Caret keys of the cell editor in edit mode: Left/Right move the caret, Home/End
 * go to the line's ends, Up/Down move between lines and never leave the cell. The browser
 * moves the caret itself wherever it can (graphemes, wrapped lines); where it cannot (the
 * caret already at the text's edge) and for Home/End and PgUp/PgDn (which WebKit on macOS
 * turns into scrolling) the default is cancelled: an unused caret key falls through to
 * scrolling the grid's scroller.
 */

export interface CaretInput {
  key: string;
  shift: boolean;
  value: string;
  start: number;
  end: number;
  direction: "forward" | "backward" | "none";
  /** The text spans several visual lines (wrapped or with line breaks). */
  multiline: boolean;
}

type Selection = { start: number; end: number; direction: "forward" | "backward" };

export type CaretAction =
  /** Leave the key to the browser: it moves the caret. */
  | { kind: "native" }
  /** Cancel the key; set the selection when given. */
  | { kind: "handled"; select?: Selection };

export const CARET_KEYS = new Set(["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End", "PageUp", "PageDown"]);

const native: CaretAction = { kind: "native" };
const nothing: CaretAction = { kind: "handled" };

export function caretAction(c: CaretInput): CaretAction {
  const len = c.value.length;
  const collapsed = c.start === c.end;
  // The moving end of the selection and the fixed one.
  const backward = c.direction === "backward" && !collapsed;
  const focus = backward ? c.start : c.end;
  const anchor = backward ? c.end : c.start;
  const to = (pos: number): CaretAction => {
    if (!c.shift) return { kind: "handled", select: { start: pos, end: pos, direction: "forward" } };
    const select: Selection = pos < anchor ? { start: pos, end: anchor, direction: "backward" } : { start: anchor, end: pos, direction: "forward" };
    return { kind: "handled", select };
  };
  switch (c.key) {
    case "ArrowLeft":
      if (c.shift) return focus === 0 ? nothing : native;
      return collapsed && c.start === 0 ? nothing : native;
    case "ArrowRight":
      if (c.shift) return focus === len ? nothing : native;
      return collapsed && c.end === len ? nothing : native;
    case "ArrowUp":
      if (!c.multiline) return to(0);
      if (c.shift ? focus === 0 : collapsed && c.start === 0) return nothing;
      return native;
    case "ArrowDown":
      if (!c.multiline) return to(len);
      if (c.shift ? focus === len : collapsed && c.end === len) return nothing;
      return native;
    case "Home": {
      const from = c.shift ? focus : c.start;
      return to(from <= 0 ? 0 : c.value.lastIndexOf("\n", from - 1) + 1);
    }
    case "End": {
      const from = c.shift ? focus : c.end;
      const nl = c.value.indexOf("\n", from);
      return to(nl < 0 ? len : nl);
    }
    case "PageUp":
    case "PageDown":
      return nothing;
  }
  return native;
}
