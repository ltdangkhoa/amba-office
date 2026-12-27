/**
 * Bullet levels and theme fonts of a slide's text, on the synthetic deck
 * `deck-themefont-pptx`: one 16:9 slide whose theme names Georgia as its heading font (the title,
 * `+mj-lt`) and Trebuchet MS as its body font (`+mn-lt`).
 *
 * Every step is a person's: a double-click on the body puts a word in edit mode and the bar's font
 * box shows the theme's name for it; Tab (a key event in the typing textarea) with the caret at the
 * paragraph start writes `lvl="1"` on the paragraph and Shift+Tab takes it back, Tab in the middle
 * of the text types a tab character, the bar's increase / decrease buttons change the level, and
 * the font box writes `a:latin typeface`. The file on disk (`ppt/slides/slide1.xml`) and the Office
 * verifier (`qa_office_check`) are checked after every write; ⌘Z takes each write back until the
 * file is byte-identical to the original.
 */
import { frames, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import type { Harness, StepContext } from "../harness";
import { hostCan } from "../host";
import { inView, isOn, stripShows, viewer } from "../slides";
import type { Scenario } from "../scenario";

const FILE = "desk/Deck.pptx";
const SLIDE_PART = "ppt/slides/slide1.xml";

interface Line {
  shape: string;
  slide: number;
  shapePara: number | null;
  text: string;
  rect: { x: number; y: number; w: number; h: number };
}
interface Layout {
  width: number;
  texts: Line[];
}

/** The `a:p` blocks of a slide part: pPr and text. */
function paragraphs(xml: string): Array<{ ppr: string; text: string; xml: string }> {
  return Array.from(xml.matchAll(/<a:p>(.*?)<\/a:p>/gs)).map((m) => ({
    ppr: m[1].match(/<a:pPr[^>]*?(?:\/>|>.*?<\/a:pPr>)/s)?.[0] ?? "",
    text: Array.from(m[1].matchAll(/<a:t>([^<]*)<\/a:t>/g)).map((t) => t[1]).join(""),
    xml: m[1],
  }));
}

const scenario: Scenario = {
  ref: "p3-levels-fonts",
  title: "Bullet levels and theme fonts of slide text",
  async run(h: Harness) {
    let abs = "";
    let pid = "";
    let original: Uint8Array = new Uint8Array();
    let current: Uint8Array = new Uint8Array();
    const verdicts: string[] = [];
    let verified = 0;

    const layout = () => hostCan("slideLayout")({ projectId: pid, path: FILE }, "vi") as Promise<Layout>;
    const textarea = () => viewer()?.querySelector<HTMLTextAreaElement>('[data-testid="slide-typing-input"]') ?? null;
    const control = (id: string) => inView(`fb-${id}`);
    const xml = async () => (await zipPart(abs, SLIDE_PART)) ?? "";
    const titlePara = async () => paragraphs(await xml()).find((p) => p.text.includes("Slide")) ?? null;
    const bodyPara = async () => paragraphs(await xml()).find((p) => p.text.length && !p.text.includes("Slide")) ?? null;
    const fontBox = () => (control("font") as HTMLInputElement | null)?.value ?? "";

    async function lineOf(which: "title" | "body"): Promise<Line> {
      const l = await layout();
      const first = l.texts.find((x) => x.slide === 0 && x.shapePara === 0);
      const t = which === "title" ? first : l.texts.find((x) => x.slide === 0 && x.shapePara !== null && x.shape !== first?.shape);
      if (!t) throw new Error(`no ${which} line in the layout`);
      return t;
    }

    async function pointOn(which: "title" | "body"): Promise<{ x: number; y: number }> {
      const [line, l] = [await lineOf(which), await layout()];
      const main = viewer()?.querySelector<HTMLElement>('[data-testid="slides-main"]');
      if (!main) throw new Error("no slide on screen");
      const r = main.getBoundingClientRect();
      const s = r.width / l.width;
      return { x: r.left + (line.rect.x + Math.min(line.rect.w / 4, 40)) * s, y: r.top + (line.rect.y + line.rect.h / 2) * s };
    }

    function pointer(type: string, x: number, y: number, target: Element) {
      const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") ? 1 : 0, pointerId: 1, pointerType: "mouse", isPrimary: true };
      target.dispatchEvent(new (type.startsWith("pointer") ? PointerEvent : MouseEvent)(type, init));
    }

    async function doubleClick(x: number, y: number) {
      const main = viewer()!.querySelector<HTMLElement>('[data-testid="slides-main"]')!;
      await sleep(600);
      for (let i = 0; i < 2; i++) {
        pointer("pointerdown", x, y, main);
        pointer("mousedown", x, y, main);
        pointer("pointerup", x, y, window as unknown as Element);
        pointer("mouseup", x, y, main);
        pointer("click", x, y, main);
        await sleep(40);
      }
      pointer("dblclick", x, y, main);
      await frames(2);
    }

    async function edit(which: "title" | "body") {
      const pt = await pointOn(which);
      await doubleClick(pt.x, pt.y);
      await waitFor(() => textarea(), `the ${which} in edit mode`, 5000);
      await waitFor(() => isOn("fb-bold") && isOn("fb-font"), "the format commands to be enabled", 5000);
    }

    async function leave() {
      press("Escape", {}, textarea()!);
      await sleep(500);
    }

    /** The caret goes to `at` in the textarea, as a click or the arrow keys leave it. */
    async function caretAt(at: number) {
      const el = textarea()!;
      el.setSelectionRange(at, at);
      el.dispatchEvent(new Event("select", { bubbles: false }));
      await sleep(150);
    }

    const readout = (shape: string, para: number, from: number, to: number) =>
      hostCan("slideFormat")({ projectId: pid, path: FILE }, 1, Number(shape), para, from, to);

    async function written(before: Uint8Array, what: string): Promise<Uint8Array> {
      const now = await waitFor(async () => {
        const b = await fileBytes(abs);
        return sameBytes(b, before) ? null : b;
      }, `${what} written to the file`, 15_000);
      await sleep(400);
      return now;
    }

    async function verify(s: StepContext, after: string) {
      const v = await officeVerify(abs);
      verified++;
      if (v.problems.length) verdicts.push(`${after}: ${v.problems.join("; ")}`);
      s.check(!v.problems.length, `qa_office_check passes after ${after}${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    }

    function clickBar(id: string) {
      const b = control(id);
      if (!b) throw new Error(`no ${id} button in the bar`);
      pointer("mousedown", 0, 0, b);
      b.click();
    }

    const lvl = (ppr: string) => /\blvl="(\d)"/.exec(ppr)?.[1] ?? "0";

    const ok = await h.step("p3lf-1", "Theme fonts in the bar", "Open the deck and double-click a word of the body: the bar's font box shows the theme's body font (Trebuchet MS) and the font list starts with the theme's heading and body fonts (Georgia, Trebuchet MS). Then the title: Georgia.", async (s) => {
      const p = await projectWith(h, "Slide levels QA", [["deck-themefont-pptx", FILE]]);
      abs = p.abs(FILE);
      pid = p.project.id;
      await openFromTree(FILE);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(1, 20_000);
      original = await fileBytes(abs);
      current = original;
      await edit("body");
      await waitFor(() => fontBox() === "Trebuchet MS", "the font box reading the theme's body font", 5000).catch(() => null);
      s.check(fontBox() === "Trebuchet MS", `the body's font box shows the theme font by its name ("${fontBox()}")`);
      const opts = Array.from(inView("tool-bar-home")!.querySelectorAll<HTMLOptionElement>("datalist option")).map((o) => o.value);
      s.check(opts[0] === "Georgia" && opts[1] === "Trebuchet MS", `the font list offers the theme fonts first (${opts.slice(0, 3).join(", ")})`);
      await leave();
      await edit("title");
      await waitFor(() => fontBox() === "Georgia", "the font box reading the theme's heading font", 5000).catch(() => null);
      s.check(fontBox() === "Georgia", `the title's font box shows the theme's heading font ("${fontBox()}")`);
      await leave();
      await s.shot();
    });
    if (!ok) {
      for (const [id, short] of [["p3lf-2", "Tab at start"], ["p3lf-3", "Shift+Tab"], ["p3lf-4", "Tab mid-text"], ["p3lf-5", "Level buttons"], ["p3lf-6", "Pick font"], ["p3lf-7", "Undo"]]) h.skip(id, short, "", "skipped: step p3lf-1 failed");
      return;
    }

    await h.step("p3lf-2", "Tab at the paragraph start: one level deeper", "In the body put the caret before the first character and press Tab: the paragraph gets lvl=\"1\" and no tab character is typed; the bar's decrease button becomes available.", async (s) => {
      await edit("body");
      const before = (await bodyPara())!.text;
      await caretAt(0);
      press("Tab", {}, textarea()!);
      current = await written(current, "Tab");
      const b = await bodyPara();
      s.check(lvl(b!.ppr) === "1", `the body paragraph has lvl="1" (${b!.ppr})`);
      s.check(b!.text === before, "no tab character was typed");
      const line = await lineOf("body");
      const r = await readout(line.shape, 0, 0, 1);
      s.check(r.level === 1, `the host reads level=${r.level}`);
      await waitFor(() => !(control("indentLess") as HTMLButtonElement | null)?.disabled, "the decrease button enabled", 5000).catch(() => null);
      s.check(!(control("indentLess") as HTMLButtonElement | null)?.disabled, "the bar's decrease-level button is available");
      s.check(document.activeElement === textarea(), "the keyboard is still in the text");
      await verify(s, "Tab");
      await s.shot();
    });

    await h.step("p3lf-3", "Shift+Tab: back one level", "Press Shift+Tab: the paragraph is at the top level again (no lvl attribute).", async (s) => {
      press("Tab", { shift: true }, textarea()!);
      current = await written(current, "Shift+Tab");
      const b = await bodyPara();
      s.check(lvl(b!.ppr) === "0" && !b!.ppr.includes("lvl="), `the body paragraph has no lvl (${b!.ppr || "no pPr"})`);
      await verify(s, "Shift+Tab");
    });

    await h.step("p3lf-4", "Tab in the middle of the text types a tab", "Put the caret inside the text and press Tab: a tab character is typed into the text and the level does not change.", async (s) => {
      const before = (await bodyPara())!.text;
      await caretAt(4);
      press("Tab", {}, textarea()!);
      s.check(textarea()!.value.includes("\t"), "the textarea has a tab character");
      current = await written(current, "the tab character");
      const b = await bodyPara();
      s.check(b!.text.includes("\t") && b!.text.replace("\t", "") === before, `the file's text has the tab (${JSON.stringify(b!.text)})`);
      s.check(lvl(b!.ppr) === "0", "the level is unchanged");
      await verify(s, "the tab character");
    });

    await h.step("p3lf-5", "Level buttons", "Press the increase-level button twice and the decrease button once: the paragraph goes to level 2 then back to level 1; at the top level the decrease button is unavailable.", async (s) => {
      clickBar("indentMore");
      current = await written(current, "increase 1");
      s.check(lvl((await bodyPara())!.ppr) === "1", "after one press the paragraph is at lvl=\"1\"");
      await waitFor(() => !(control("indentMore") as HTMLButtonElement | null)?.disabled, "the bar ready", 5000).catch(() => null);
      clickBar("indentMore");
      current = await written(current, "increase 2");
      s.check(lvl((await bodyPara())!.ppr) === "2", "after two presses the paragraph is at lvl=\"2\"");
      await verify(s, "increase 2");
      clickBar("indentLess");
      current = await written(current, "decrease");
      s.check(lvl((await bodyPara())!.ppr) === "1", "after the decrease the paragraph is at lvl=\"1\"");
      clickBar("indentLess");
      current = await written(current, "decrease 2");
      s.check(lvl((await bodyPara())!.ppr) === "0", "back at the top level");
      await waitFor(() => (control("indentLess") as HTMLButtonElement | null)?.disabled, "the decrease button disabled at the top", 5000).catch(() => null);
      s.check(!!(control("indentLess") as HTMLButtonElement | null)?.disabled, "the decrease button is unavailable at the top level");
      await verify(s, "decrease 2");
    });

    await h.step("p3lf-6", "Picking a font writes the typeface", "Type Cambria in the font box and confirm: the word's run gets a:latin typeface=\"Cambria\" and the box shows Cambria; the rest of the text keeps the theme font.", async (s) => {
      // The caret sits next to the typed tab (a pending format); select the first word instead.
      const ta = textarea()!;
      ta.setSelectionRange(0, 3);
      ta.dispatchEvent(new Event("select", { bubbles: false }));
      await sleep(300);
      const box = control("font") as HTMLInputElement;
      box.focus();
      box.value = "Cambria";
      box.dispatchEvent(new Event("input", { bubbles: true }));
      box.dispatchEvent(new Event("change", { bubbles: true }));
      current = await written(current, "the font");
      const b = await bodyPara();
      s.check(/<a:latin typeface="Cambria"/.test(b!.xml), "a run has a:latin typeface=\"Cambria\"");
      s.check(/<a:r>(?:(?!<a:latin).)*?<a:t>[^<]*<\/a:t><\/a:r>/s.test(b!.xml) || (b!.xml.match(/<a:r>/g) ?? []).length >= 2, "the other text is in runs of its own (the theme font)");
      await waitFor(() => fontBox() === "Cambria", "the font box reading Cambria", 5000).catch(() => null);
      s.check(fontBox() === "Cambria", `the font box shows "${fontBox()}"`);
      s.check(document.activeElement === textarea(), "the keyboard went back to the text");
      await verify(s, "the font");
    });

    await h.step("p3lf-7", "⌘Z takes every write back", "⌘Z once per write: the file is byte-identical to the original.", async (s) => {
      await leave();
      const root = viewer()!;
      let presses = 0;
      while (!sameBytes(current, original) && presses < 20) {
        root.focus({ preventScroll: true });
        press("z", { meta: true }, root);
        presses++;
        current = await written(current, `⌘Z ${presses}`);
        await verify(s, `⌘Z ${presses}`);
      }
      s.check(sameBytes(current, original), `after ${presses} × ⌘Z the file is byte-identical to the original`);
      const t = await titlePara();
      s.check(!!t && !t.ppr.includes("lvl="), "the title still has no level");
      s.must(verified > 0, `the verifier ran ${verified} times`);
      s.check(!verdicts.length, verdicts.length ? `verifier problems: ${verdicts.join(" | ")}` : "the verifier passed after every write");
    });
  },
};

export default scenario;
