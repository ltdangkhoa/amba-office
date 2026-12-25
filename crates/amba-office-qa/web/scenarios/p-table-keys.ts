/**
 * The keys of a slide table cell, as PowerPoint has them, and the agent's column op.
 * The deck is the synthetic `pptx-edit-bang-so-lieu` fixture:
 * slide 1 has a plain 4 × 4 table "Doanh thu", slide 2 a 4 × 3 table "Gộp ô" with a merged
 * header row (gridSpan 3), a cell spanning two rows (rowSpan 2) and a cell spanning two
 * columns in the last row. Everything goes through the real slide view: double-click typing,
 * keys on the typing textarea. Tab / Shift+Tab move between cells and select the text, the
 * arrows at a cell's edge go on into the neighbouring cell, Ctrl+Tab types a tab, Alt+Shift+→
 * demotes the paragraph, and a merged cell is visited once. One agent write, which the app
 * hands in (`tableKeys`), inserts a column. Then the tab is closed and reopened
 * and the file is checked.
 */
import { press, sleep, testId, waitFor } from "../dom";
import { closeFile, officeVerify, openFromTree, projectWith, zipPart } from "../files";
import type { Harness, StepContext } from "../harness";
import { hostCan } from "../host";
import { fileSlides, inView, pickThumb, stripShows, viewer } from "../slides";
import type { Scenario } from "../scenario";

const FILE = "desk/Bang.pptx";
const PLAIN = "Doanh thu theo khu vực (triệu đồng)";
const MERGED = "Tồn kho";

interface Line {
  slide: number;
  shape: string;
  cell?: [number, number] | null;
  text: string;
  rect: { x: number; y: number; w: number; h: number };
}
interface Layout {
  width: number;
  slides: Array<{ title: string }>;
  texts: Line[];
}

function pointer(type: string, x: number, y: number, target: EventTarget) {
  const init = { bubbles: true, cancelable: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("up") || type === "click" || type === "dblclick" ? 0 : 1, detail: type === "dblclick" ? 2 : 1 };
  target.dispatchEvent(type.startsWith("pointer") ? new PointerEvent(type, { ...init, pointerId: 1, isPrimary: true }) : new MouseEvent(type, init));
}

/** The `a:p` blocks of a slide part as (pPr, text). */
function paras(xml: string): Array<{ ppr: string; text: string }> {
  return Array.from(xml.matchAll(/<a:p>([\s\S]*?)<\/a:p>/g)).map((m) => ({
    ppr: /<a:pPr[^>]*\/?>/.exec(m[1])?.[0] ?? "",
    text: Array.from(m[1].matchAll(/<a:t>([^<]*)<\/a:t>/g)).map((t) => t[1]).join(""),
  }));
}

/** `insertColumn`: the agent's write of `ptk-7`, a column after column 4 of the table on slide 1. */
export const tableKeys = (insertColumn: (at: { abs: string; projectId: string }) => Promise<unknown>): Scenario => ({
  ref: "p-table-keys",
  title: "Slide table cells: Tab, arrows, Ctrl+Tab, Alt+Shift+→, merged cells, agent column insert",
  async run(h: Harness) {
    h.stepDeadlineMs = 120_000;
    let abs = "";
    let pid = "";
    const layout = () => hostCan("slideLayout")({ projectId: pid, path: FILE }, "vi") as Promise<Layout>;
    const main = () => viewer()!.querySelector<HTMLElement>('[data-testid="slides-main"]')!;
    const input = () => viewer()?.querySelector<HTMLTextAreaElement>('[data-testid="slide-typing-input"]') ?? null;
    const slideOf = async (title: string) => (await layout()).slides.findIndex((s) => s.title.trim() === title);
    async function xmlOf(title: string): Promise<string> {
      const i = await slideOf(title);
      return (await zipPart(abs, (await fileSlides(abs))[i].part)) ?? "";
    }
    async function until(title: string, pred: (xml: string) => boolean, what: string): Promise<string> {
      let last = "";
      await waitFor(async () => {
        last = await xmlOf(title).catch(() => "");
        return pred(last) || null;
      }, what, 15_000).catch(() => undefined);
      return last;
    }
    async function leave() {
      const ta = input();
      if (ta) press("Escape", {}, ta);
      await waitFor(() => !input() && !inView("slide-typing-overlay"), "edit mode to end", 6000).catch(() => undefined);
      await sleep(250);
    }
    async function toSlide(title: string) {
      await pickThumb(await slideOf(title));
      await sleep(300);
    }
    /** Double-clicks the table cell whose text starts with `text`; the caret goes to `caret`. */
    async function edit(title: string, text: string, caret: "start" | "end"): Promise<HTMLTextAreaElement> {
      const l = await layout();
      const i = l.slides.findIndex((s) => s.title.trim() === title);
      const line = l.texts.find((t) => t.slide === i && t.cell && t.text.trim().startsWith(text));
      if (!line) throw new Error(`no cell "${text}" on "${title}"`);
      const r = main().getBoundingClientRect();
      const k = r.width / l.width;
      const p = { x: r.left + (line.rect.x + Math.min(line.rect.w / 4, 20)) * k, y: r.top + (line.rect.y + line.rect.h / 2) * k };
      await sleep(500);
      for (let n = 0; n < 2; n++) {
        pointer("pointerdown", p.x, p.y, main());
        pointer("mousedown", p.x, p.y, main());
        pointer("pointerup", p.x, p.y, window);
        pointer("mouseup", p.x, p.y, main());
        pointer("click", p.x, p.y, main());
        await sleep(40);
      }
      pointer("dblclick", p.x, p.y, main());
      const ta = await waitFor(() => input(), "the typing textarea", 5000);
      ta.focus({ preventScroll: true });
      const at = caret === "start" ? 0 : ta.value.length;
      ta.setSelectionRange(at, at);
      ta.dispatchEvent(new Event("select", { bubbles: true }));
      ta.dispatchEvent(new KeyboardEvent("keyup", { key: "ArrowRight", bubbles: true }));
      return ta;
    }
    /** Presses `key` in the textarea and waits until another paragraph (`want`) is edited. */
    async function hop(key: string, mods: Parameters<typeof press>[1], want: (v: string) => boolean, what: string): Promise<string> {
      press(key, mods, input()!);
      await waitFor(() => (input() && want(input()!.value)) || null, what, 6000).catch(() => undefined);
      await sleep(120);
      return input()?.value ?? "";
    }
    const sel = () => [input()?.selectionStart ?? -1, input()?.selectionEnd ?? -1];
    async function verify(s: StepContext, after: string) {
      const v = await officeVerify(abs);
      s.check(!v.problems.length, `qa_office_check passes after ${after}${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    }
    const step = (id: string, short: string, text: string, body: (s: StepContext) => Promise<void>) =>
      h.step(id, short, text, async (s) => {
        await leave();
        await body(s);
      });

    const opened = await step("ptk-1", "Open the table deck", `Open Bang.pptx: 2 slides, a plain table on slide 1 and a merged table on slide 2.`, async (s) => {
      const p = await projectWith(h, "Table keys QA", [["pptx-edit-bang-so-lieu", FILE]]);
      abs = p.abs(FILE);
      pid = p.project.id;
      await openFromTree(FILE);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(2, 20_000);
      const l = await layout();
      s.check(l.slides.map((x) => x.title.trim()).join("|") === `${PLAIN}|${MERGED}`, `titles: ${l.slides.map((x) => x.title).join(" | ")}`);
      s.check(l.texts.some((t) => t.slide === 1 && t.cell), "slide 2 has table cell text");
    });
    if (!opened) return;

    await step("ptk-2", "Tab and Shift+Tab move between cells", `On slide 1 double-click "Hồ Chí Minh". Tab: "4.200" is edited with all its text selected; Tab, Tab: "5.100"; Tab: "Hà Nội" on the next row; Shift+Tab: back to "5.100".`, async (s) => {
      await toSlide(PLAIN);
      await edit(PLAIN, "Hồ Chí Minh", "start");
      let v = await hop("Tab", {}, (x) => x === "4.200", "Tab into the next cell");
      s.check(v === "4.200" && sel().join() === "0,5", `Tab: editing "${v}", selection ${sel().join("–")}`);
      await hop("Tab", {}, (x) => x === "4.650", "Tab");
      v = await hop("Tab", {}, (x) => x === "5.100", "Tab");
      s.check(v === "5.100", `two more Tabs: editing "${v}"`);
      v = await hop("Tab", {}, (x) => x === "Hà Nội", "Tab onto the next row");
      s.check(v === "Hà Nội" && sel().join() === `0,${v.length}`, `Tab at the row's end: editing "${v}" (next row)`);
      v = await hop("Tab", { shift: true }, (x) => x === "5.100", "Shift+Tab");
      s.check(v === "5.100", `Shift+Tab: editing "${v}"`);
    });

    await step("ptk-3", "The arrows at a cell's edge move into the neighbouring cell", `In "Hà Nội" with the caret at the end: → goes to "2.900" (caret at its start), ← back to "Hà Nội" (caret at its end), ↓ to "Đà Nẵng", ↑ to "Hà Nội", ↑ to "Hồ Chí Minh".`, async (s) => {
      await edit(PLAIN, "Hà Nội", "end");
      let v = await hop("ArrowRight", {}, (x) => x === "2.900", "→ at the end");
      s.check(v === "2.900" && sel().join() === "0,0", `→: editing "${v}" at ${sel().join("–")}`);
      v = await hop("ArrowLeft", {}, (x) => x === "Hà Nội", "← at the start");
      s.check(v === "Hà Nội" && sel().join() === `${v.length},${v.length}`, `←: editing "${v}" at ${sel().join("–")}`);
      v = await hop("ArrowDown", {}, (x) => x === "Đà Nẵng", "↓ on the last line");
      s.check(v === "Đà Nẵng", `↓: editing "${v}"`);
      v = await hop("ArrowUp", {}, (x) => x === "Hà Nội", "↑ on the first line");
      s.check(v === "Hà Nội", `↑: editing "${v}"`);
      v = await hop("ArrowUp", {}, (x) => x === "Hồ Chí Minh", "↑ again");
      s.check(v === "Hồ Chí Minh", `↑ again: editing "${v}"`);
    });

    await step("ptk-4", "Ctrl+Tab types a tab in the cell", `Double-click "Đà Nẵng", caret at the end, Ctrl+Tab: the cell is still edited and its text ends with a tab; the file has it.`, async (s) => {
      await edit(PLAIN, "Đà Nẵng", "end");
      press("Tab", { ctrl: true }, input()!);
      await sleep(200);
      s.check(input()?.value === "Đà Nẵng\t", `after Ctrl+Tab: editing ${JSON.stringify(input()?.value)}`);
      await leave();
      const xml = await until(PLAIN, (x) => paras(x).some((q) => q.text === "Đà Nẵng\t"), "the tab in the file");
      s.check(paras(xml).some((q) => q.text === "Đà Nẵng\t"), "the file has \"Đà Nẵng\" followed by a tab");
      await verify(s, "Ctrl+Tab");
    });

    await step("ptk-5", "Alt+Shift+→ demotes the paragraph in a cell", `Double-click "Hà Nội", caret at the start, Alt+Shift+→: the cell's paragraph gets level 1 in the file; the cell stays in edit mode.`, async (s) => {
      await edit(PLAIN, "Hà Nội", "start");
      press("ArrowRight", { alt: true, shift: true }, input()!);
      const xml = await until(PLAIN, (x) => paras(x).some((q) => q.text === "Hà Nội" && q.ppr.includes('lvl="1"')), "the level in the file");
      s.check(paras(xml).some((q) => q.text === "Hà Nội" && q.ppr.includes('lvl="1"')), "\"Hà Nội\" has lvl=\"1\"");
      s.check(input()?.value === "Hà Nội", `still editing "${input()?.value}"`);
      await verify(s, "Alt+Shift+→");
    });

    await step("ptk-6", "A merged cell is visited once", `On slide 2 double-click the merged header "Báo cáo tồn kho…" and press Tab 7 times: the cells come in reading order, the cell spanning two rows and the cell spanning two columns once each, the covered cells never; no row is added.`, async (s) => {
      await toSlide(MERGED);
      await edit(MERGED, "Báo cáo tồn kho", "start");
      const l = await layout();
      const i = await slideOf(MERGED);
      const cellOf = (v: string) => l.texts.find((t) => t.slide === i && t.cell && t.text.trim() && v.startsWith(t.text.trim()))?.cell ?? null;
      const seen: string[] = [String(cellOf(input()!.value))];
      for (let n = 0; n < 7; n++) {
        const was = input()?.value;
        await hop("Tab", {}, (x) => x !== was, `Tab ${n + 1}`);
        seen.push(String(cellOf(input()?.value ?? "")));
      }
      const want = ["0,0", "1,0", "1,1", "1,2", "2,1", "2,2", "3,0", "3,1"];
      s.check(seen.join(" ") === want.join(" "), `cells visited: ${seen.join(" ")} (want ${want.join(" ")})`);
      await leave();
      const rows = (await xmlOf(MERGED)).match(/<a:tr\b/g)?.length ?? 0;
      s.check(rows === 4, `the merged table still has 4 rows: ${rows}`);
    });

    await step("ptk-7", "The agent inserts a column", `The agent (the app's own write to the file) runs add_table_columns after column 4 on slide 1: the file has 5 grid columns and every row 5 cells; the deck view keeps showing the deck.`, async (s) => {
      await insertColumn({ abs, projectId: pid });
      const xml = await until(PLAIN, (x) => (x.match(/<a:gridCol\b/g)?.length ?? 0) === 5, "5 columns in the file");
      const cols = xml.match(/<a:gridCol\b/g)?.length ?? 0;
      const rows = Array.from(xml.matchAll(/<a:tr\b[\s\S]*?<\/a:tr>/g)).map((m) => m[0].match(/<a:tc\b/g)?.length ?? 0);
      s.check(cols === 5 && rows.length === 4 && rows.every((n) => n === 5), `grid ${cols} columns; cells per row ${rows.join(",")}`);
      s.check(!!viewer(), "the deck view is still open");
      await verify(s, "the agent's column insert");
    });

    await step("ptk-8", "Close, reopen: the text and the table are in the file", `Close the tab and open Bang.pptx again: "Đà Nẵng" + tab, "Hà Nội" at level 1, the plain table 4 × 5, the merged table 4 rows with its merges.`, async (s) => {
      await closeFile(FILE);
      await openFromTree(FILE);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(2, 20_000);
      const plain = await xmlOf(PLAIN);
      const p = paras(plain);
      s.check(p.some((q) => q.text === "Đà Nẵng\t"), "the tab typed with Ctrl+Tab (ptk-4)");
      s.check(p.some((q) => q.text === "Hà Nội" && q.ppr.includes('lvl="1"')), "the level from Alt+Shift+→ (ptk-5)");
      s.check((plain.match(/<a:gridCol\b/g)?.length ?? 0) === 5, "5 columns after the agent's insert (ptk-7)");
      const merged = await xmlOf(MERGED);
      s.check((merged.match(/<a:tr\b/g)?.length ?? 0) === 4 && merged.includes('gridSpan="3"') && merged.includes('rowSpan="2"'), "the merged table is unchanged (ptk-6)");
      const l = await layout();
      s.check(l.texts.some((t) => t.slide === 0 && t.text.trim() === "Hồ Chí Minh"), "the reopened deck shows the cell texts");
      await verify(s, "reopen");
    });
  },
});
