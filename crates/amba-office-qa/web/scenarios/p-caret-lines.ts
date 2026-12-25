/**
 * Where the caret is drawn while typing on a slide, in the synthetic `deck-lines-pptx`: slide 1 has a
 * paragraph over several lines, slide 2 a table whose middle column has a cell over two rows.
 *
 * The end of a line that goes on and the start of the next one are the same offset in the text, so
 * the offset alone does not tell the line. Every check therefore reads the caret on the screen and
 * compares it with the lines of the layout: ↓ and ↑ along the left edge, a click there, and typing
 * there. In the table ↑ and ↓ stay in their column, into the merged cell and out of it.
 */
import { press, sleep, testId, waitFor } from "../dom";
import { officeVerify, openFromTree, projectWith } from "../files";
import type { Harness, StepContext } from "../harness";
import { hostCan } from "../host";
import { inView, pickThumb, stripShows, viewer } from "../slides";
import type { Scenario } from "../scenario";

const FILE = "desk/CaretLines.pptx";
/** How far the caret may be from a line's edge, CSS px. */
const NEAR = 4;

interface Line {
  slide: number;
  paragraph: number;
  cell?: [number, number] | null;
  start: number;
  text: string;
  rect: { x: number; y: number; w: number; h: number };
}
interface Layout {
  width: number;
  texts: Line[];
}

function pointer(type: string, x: number, y: number, target: EventTarget) {
  const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") ? 1 : 0 };
  target.dispatchEvent(type.startsWith("pointer") ? new PointerEvent(type, { ...init, pointerId: 1, pointerType: "mouse", isPrimary: true }) : new MouseEvent(type, init));
}

const scenario: Scenario = {
  ref: "p-caret-lines",
  title: "Slide text: the caret on the line and in the column the user sees",
  async run(h: Harness) {
    h.stepDeadlineMs = 60_000;
    let abs = "";
    let pid = "";
    const layout = () => hostCan("slideLayout")({ projectId: pid, path: FILE }, "vi") as Promise<Layout>;
    const main = () => viewer()!.querySelector<HTMLElement>('[data-testid="slides-main"]')!;
    const input = () => viewer()?.querySelector<HTMLTextAreaElement>('[data-testid="slide-typing-input"]') ?? null;
    /** A place on the slide, points, as client px. */
    const client = (l: Layout, x: number, y: number) => {
      const r = main().getBoundingClientRect();
      return { x: r.left + (x * r.width) / l.width, y: r.top + (y * r.width) / l.width };
    };
    const longLines = (l: Layout) => l.texts.filter((t) => t.slide === 0 && t.text.includes("bốn")).sort((a, b) => a.start - b.start);

    /** The caret as drawn over the slide, once the file has what was typed. */
    async function drawnCaret(): Promise<{ x: number; y: number }> {
      await sleep(80);
      const el = await waitFor(() => (inView("slide-typing-overlay") ? null : main().querySelector<HTMLElement>('[data-mark="caret"]')), "the caret over the slide", 15_000);
      const r = el.getBoundingClientRect();
      return { x: r.left, y: r.top + r.height / 2 };
    }

    /** "line 2, 0 px from its start": the line of the long paragraph the caret is drawn on. */
    async function seen(): Promise<{ line: number; fromStart: number; fromEnd: number; text: string }> {
      const c = await drawnCaret();
      const l = await layout();
      const lines = longLines(l);
      const line = lines.findIndex(({ rect }) => c.y > client(l, 0, rect.y).y && c.y < client(l, 0, rect.y + rect.h).y);
      const rect = lines[line]?.rect;
      const fromStart = rect ? Math.round(c.x - client(l, rect.x, 0).x) : NaN;
      const fromEnd = rect ? Math.round(client(l, rect.x + rect.w, 0).x - c.x) : NaN;
      return { line: line + 1, fromStart, fromEnd, text: `line ${line + 1}, ${fromStart} px after its start` };
    }

    async function atStartOf(s: StepContext, line: number, after: string) {
      const c = await seen();
      s.check(c.line === line && Math.abs(c.fromStart) <= NEAR, `${after}: the caret is drawn at the start of line ${line} (${c.text})`);
    }

    async function clickAt(x: number, y: number, times = 1) {
      await sleep(600);
      for (let n = 0; n < times; n++) {
        pointer("pointerdown", x, y, main());
        pointer("mousedown", x, y, main());
        pointer("pointerup", x, y, window);
        pointer("mouseup", x, y, main());
        pointer("click", x, y, main());
        await sleep(40);
      }
      if (times === 2) pointer("dblclick", x, y, main());
    }

    /** Leaves the text, double-clicks `line` and puts the caret before its paragraph's first character. */
    async function edit(line: Line, l: Layout): Promise<HTMLTextAreaElement> {
      if (input()) press("Escape", {}, input()!);
      await waitFor(() => !input(), "edit mode to end", 15_000);
      const p = client(l, line.rect.x + Math.min(line.rect.w / 4, 20), line.rect.y + line.rect.h / 2);
      await clickAt(p.x, p.y, 2);
      const ta = await waitFor(() => input(), "the typing textarea", 5000);
      ta.focus({ preventScroll: true });
      ta.setSelectionRange(0, 0);
      ta.dispatchEvent(new Event("select", { bubbles: true }));
      await sleep(100);
      return ta;
    }

    /** Types at the caret, as the textarea reports it. */
    function type(ta: HTMLTextAreaElement, text: string) {
      ta.setRangeText(text, ta.selectionStart, ta.selectionEnd, "end");
      ta.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: text }));
    }

    const opened = await h.step("pcl-1", "Open the deck", "Open CaretLines.pptx: slide 1 has a paragraph over at least four lines, slide 2 a table with a cell over two rows in its middle column.", async (s) => {
      const p = await projectWith(h, "Caret lines QA", [["deck-lines-pptx", FILE]]);
      abs = p.abs(FILE);
      pid = p.project.id;
      await openFromTree(FILE);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(2, 20_000);
      const l = await layout();
      const lines = longLines(l);
      s.must(lines.length >= 4 && new Set(lines.map((t) => t.paragraph)).size === 1, `the long paragraph has ${lines.length} lines`);
      s.must(l.texts.some((t) => t.slide === 1 && String(t.cell) === "1,1" && t.text === "Ô gộp dọc") && !l.texts.some((t) => String(t.cell) === "2,1"), "the merged cell is at row 2, column 2 and covers row 3");
      await s.shot();
    });
    if (!opened) return;

    await h.step("pcl-2", "↓ and ↑ along the left edge", "With the caret before the first character press ↓ twice, then ↑ twice: it goes to the start of line 2, of line 3, back to line 2 and line 1.", async (s) => {
      const l = await layout();
      const ta = await edit(longLines(l)[0], l);
      await atStartOf(s, 1, "before the first character");
      for (const [key, line] of [["ArrowDown", 2], ["ArrowDown", 3], ["ArrowUp", 2], ["ArrowUp", 1]] as const) {
        press(key, {}, ta);
        await atStartOf(s, line, key === "ArrowDown" ? "↓" : "↑");
      }
      await s.shot();
    });

    await h.step("pcl-3", "A click at a line's start and at a line's end", "Click just before the first letter of line 2: the caret is drawn there. Click after the last letter of line 1: it is drawn there.", async (s) => {
      const l = await layout();
      const [one, two] = longLines(l);
      await edit(one, l);
      const start = client(l, two.rect.x + 1, two.rect.y + two.rect.h / 2);
      await clickAt(start.x, start.y);
      await atStartOf(s, 2, "a click before line 2");
      const end = client(l, one.rect.x + one.rect.w - 1, one.rect.y + one.rect.h / 2);
      await clickAt(end.x, end.y);
      const c = await seen();
      // The blank at the break may count as part of the line, or not.
      s.check(c.line === 1 && Math.abs(c.fromEnd) <= 3 * NEAR, `a click at the end of line 1: the caret is drawn there (${c.text}, ${c.fromEnd} px before its end)`);
      await s.shot();
    });

    await h.step("pcl-4", "Typing at a line's start", "↓ from the first character to the start of line 2. Type a space, wait until the slide shows it: it is in the text at that place and the caret is still at the start of line 2. Type a letter: it is the first one of line 2 and the caret is behind it.", async (s) => {
      const l = await layout();
      const [one, two] = longLines(l);
      const ta = await edit(one, l);
      const was = Array.from(ta.value);
      const at = two.start;
      press("ArrowDown", {}, ta);
      await atStartOf(s, 2, "↓");
      type(ta, " ");
      await sleep(600);
      await atStartOf(s, 2, "a space typed");
      s.check(ta.value === `${was.slice(0, at).join("")} ${was.slice(at).join("")}`, "the space is where the caret was");
      type(ta, "x");
      await sleep(600);
      const c = await seen();
      s.check(ta.value === `${was.slice(0, at).join("")} x${was.slice(at).join("")}`, "the letter is behind the space");
      const now = longLines(await layout())[1];
      s.check(now.text.startsWith("x"), `line 2 begins with the letter ("${now.text.slice(0, 12)}…")`);
      s.check(c.line === 2 && c.fromStart > 2 && c.fromStart < 40, `the caret is drawn behind it (${c.text})`);
      const v = await officeVerify(abs);
      s.check(!v.problems.length, `the file check passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
      await s.shot();
    });

    await h.step("pcl-5", "↑ and ↓ stay in the column at a merged cell", `On slide 2 edit "Dưới giữa", below the cell over two rows. ↑ goes into "Ô gộp dọc", ↓ from there back to "Dưới giữa". The caret is drawn in the middle column each time.`, async (s) => {
      if (input()) press("Escape", {}, input()!);
      await waitFor(() => !input(), "edit mode to end", 15_000);
      await pickThumb(1);
      await sleep(300);
      const l = await layout();
      const cell = (text: string) => l.texts.find((t) => t.slide === 1 && t.cell && t.text === text)!;
      const [merged, below, left, right] = [cell("Ô gộp dọc"), cell("Dưới giữa"), cell("Trái hai"), cell("Phải hai")];
      await edit(below, l);
      for (const [key, want] of [["ArrowUp", merged], ["ArrowDown", below]] as const) {
        press(key, {}, input()!);
        await sleep(300);
        const c = await drawnCaret();
        const [from, to] = [client(l, want.rect.x, want.rect.y), client(l, want.rect.x + want.rect.w, want.rect.y + want.rect.h)];
        const column = c.x < client(l, merged.rect.x, 0).x - NEAR ? "the left column" : c.x > client(l, right.rect.x, 0).x - NEAR ? "the right column" : "the middle column";
        s.check(c.x >= from.x - NEAR && c.x <= to.x + NEAR && c.y > from.y && c.y < to.y, `${key === "ArrowUp" ? "↑" : "↓"}: the caret is drawn in "${want.text}" (it is in ${column}, "${input()?.value}")`);
        s.check(input()?.value === want.text, `editing "${input()?.value}"`);
      }
      s.check(left.rect.x < merged.rect.x && merged.rect.x < right.rect.x, "the three columns are side by side");
      await s.shot();
    });

    await h.step("pcl-6", "A double click on an empty line inside a paragraph", `On slide 2 press Shift+Enter twice behind the first word of "Dưới trái" and leave the text. Double-click the empty line between the two others: nothing is selected, the caret is on that line. Type a letter: it stands there alone, both line breaks are still there.`, async (s) => {
      const cellLines = (l: Layout) => l.texts.filter((t) => t.slide === 1 && String(t.cell) === "3,0").sort((a, b) => a.start - b.start);
      const l = await layout();
      const ta = await edit(cellLines(l)[0], l);
      const [first, second] = ["Dưới", " trái"];
      s.must(ta.value === first + second, `editing "${ta.value}"`);
      ta.setSelectionRange(first.length, first.length);
      ta.dispatchEvent(new Event("select", { bubbles: true }));
      for (let n = 0; n < 2; n++) press("Enter", { shift: true }, ta);
      s.must(ta.value === `${first}\u000b\u000b${second}`, "two line breaks are typed");
      press("Escape", {}, ta);
      await waitFor(() => !input(), "edit mode to end", 15_000);
      await sleep(1000);
      const now = await layout();
      const lines = cellLines(now);
      s.must(lines.length === 3 && lines[1].text === "", `the cell has ${lines.length} lines, the middle one is empty`);
      const { rect, start } = lines[1];
      const at = client(now, rect.x + 1, rect.y + rect.h / 2);
      await clickAt(at.x, at.y, 2);
      const again = await waitFor(() => input(), "the typing textarea", 5000);
      s.check(again.selectionStart === start && again.selectionEnd === start, `nothing is selected, the caret is behind the first break (${again.selectionStart} to ${again.selectionEnd})`);
      const c = await drawnCaret();
      s.check(c.y > client(now, 0, rect.y).y && c.y < client(now, 0, rect.y + rect.h).y, "the caret is drawn on the empty line");
      type(again, "x");
      s.check(again.value === `${first}\u000bx\u000b${second}`, "the letter is alone on its line");
      await sleep(1000);
      s.check(cellLines(await layout()).map((t) => t.text).join("|") === `${first}|x|${second}`, "the slide shows the three lines");
      const v = await officeVerify(abs);
      s.check(!v.problems.length, `the file check passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
      await s.shot();
    });
  },
};

export default scenario;
