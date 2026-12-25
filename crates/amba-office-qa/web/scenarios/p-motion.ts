/**
 * What a slide moves with stays through the edits of the slide view, on the synthetic
 * `deck-motion-pptx`: slide 1 has a transition, a line of its body, a text box and a block that
 * fade in, a film that a click plays and a button to the next slide (both with a link that has no
 * relationship); slide 2 has another transition and one animated shape; slide 3 stands still.
 *
 * Every step is a person's: a line typed into the body above the animated one, the block deleted
 * by its menu, the slide duplicated (⌘D) and the copy moved (⌥↓), then ⌘Z. After each write the
 * slides are read from the disk, and their transition and their whole timing tree are compared with
 * what they were before, changed only as the step says. The comparison is made here, from the XML,
 * not by the editor's own reader.
 */
import { click, frames, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipNames, zipPart } from "../files";
import type { Harness, StepContext } from "../harness";
import { hostCan } from "../host";
import type { Scenario } from "../scenario";
import { fileSlides, pickThumb, stripKey, stripShows, thumb, viewer, written } from "../slides";

const FILE = "desk/Chuyen dong.pptx";
const FILM = "ppt/media/media1.mp4";
const BLOCK = "Khối hiện dần";
const LINE = "Một rưỡi";
/** Who moves on slide 1 and slide 2, as `moves` tells it. */
const FIRST = ["Content Placeholder “Ba”", "Hộp hiện dần", BLOCK, "Phim"];
const SECOND = ["Hình hiện dần"];
const STEPS: Array<[id: string, short: string]> = [
  ["pm-1", "Open the deck: what moves on its slides"],
  ["pm-2", "A line typed above the animated one"],
  ["pm-3", "Deleting an animated block"],
  ["pm-4", "⌘D duplicates the slide with its motion"],
  ["pm-5", "⌥↓ moves the copy"],
  ["pm-6", "⌘Z restores the original bytes"],
];

interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}
interface Layout {
  width: number;
  slides: Array<{ shapes: Array<{ name: string; rect: Rect }> }>;
  texts: Array<{ slide: number; text: string; rect: Rect }>;
}

/** The slide as read from the disk. */
interface Moving {
  doc: Document;
  /** Who is animated, by name; with the text of the paragraph when only that is. */
  moves: string[];
  /** Animations of a shape or a paragraph that is not there. */
  lost: string[];
  /** The transition and the timing tree, as XML. */
  transition: string;
  timing: string;
}

const all = (root: Document | Element, name: string) => Array.from(root.getElementsByTagName(name));
const xmlOf = (els: Element[]) => els.map((e) => new XMLSerializer().serializeToString(e)).join("");
const NOT_MOTION = ["p:cSld", "p:clrMapOvr", "p:timing"];

function read(xml: string): Moving {
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  if (doc.querySelector("parsererror")) throw new Error("the slide is not well-formed XML");
  const shapes = new Map(all(doc, "p:cNvPr").map((c) => [c.getAttribute("id"), c]));
  const moves: string[] = [];
  const lost: string[] = [];
  const timing = all(doc, "p:timing");
  for (const aim of timing.flatMap((t) => all(t, "p:spTgt"))) {
    const id = aim.getAttribute("spid");
    const named = shapes.get(id);
    const name = named?.getAttribute("name") ?? "";
    const range = all(aim, "p:pRg")[0];
    let who = name;
    if (!named) lost.push(`shape ${id}`);
    else if (range) {
      const lines = all(named.parentElement!.parentElement!, "a:p");
      const [from, to] = ["st", "end"].map((k) => Number(range.getAttribute(k)));
      if (!(to < lines.length)) lost.push(`paragraph ${to + 1} of ${name}`);
      who = `${name} “${lines.slice(from, to + 1).map((p) => all(p, "a:t").map((t) => t.textContent).join("")).join(" / ").normalize("NFC")}”`;
    }
    if (named && !moves.includes(who)) moves.push(who);
  }
  for (const built of timing.flatMap((t) => all(t, "p:bldP"))) if (!shapes.has(built.getAttribute("spid"))) lost.push(`the build of shape ${built.getAttribute("spid")}`);
  const beside = Array.from(doc.documentElement.children).filter((e) => !NOT_MOTION.includes(e.tagName));
  return { doc, moves, lost, transition: xmlOf(beside), timing: xmlOf(timing) };
}

/** The timing `was` had, with its animated paragraph one line further down. */
function oneLineDown(was: Moving): string {
  const tree = was.doc.cloneNode(true) as Document;
  for (const r of all(tree, "p:pRg")) for (const k of ["st", "end"]) r.setAttribute(k, String(Number(r.getAttribute(k)) + 1));
  return xmlOf(all(tree, "p:timing"));
}

/** The timing `was` had, without the clicks and the build of the shape `name`. */
function without(was: Moving, name: string): string {
  const tree = was.doc.cloneNode(true) as Document;
  const id = all(tree, "p:cNvPr").find((c) => c.getAttribute("name") === name)?.getAttribute("id");
  const main = all(tree, "p:cTn").find((c) => c.getAttribute("nodeType") === "mainSeq")!;
  const clicks = Array.from(main.children).find((c) => c.tagName === "p:childTnLst")!;
  for (const c of Array.from(clicks.children)) if (all(c, "p:spTgt").some((t) => t.getAttribute("spid") === id)) c.remove();
  for (const b of all(tree, "p:bldP")) if (b.getAttribute("spid") === id) b.remove();
  return xmlOf(all(tree, "p:timing"));
}

/** Where two texts part, for a report. */
function parting(a: string, b: string): string {
  let i = 0;
  while (i < a.length && a[i] === b[i]) i++;
  return `expected …${a.slice(Math.max(0, i - 40), i + 80)}… but the file has …${b.slice(Math.max(0, i - 40), i + 80)}…`;
}

const scenario: Scenario = {
  ref: "p-motion",
  title: "Transitions, animations and a film stay through slide edits",
  async run(h: Harness) {
    let abs = "";
    let pid = "";
    let original: Uint8Array = new Uint8Array();
    let current: Uint8Array = new Uint8Array();

    const layout = () => hostCan("slideLayout")({ projectId: pid, path: FILE }, "vi") as Promise<Layout>;
    const main = () => viewer()!.querySelector<HTMLElement>('[data-testid="slides-main"]')!;
    const input = () => viewer()?.querySelector<HTMLTextAreaElement>('[data-testid="slide-typing-input"]') ?? null;

    async function middleOf(rect: Rect): Promise<[x: number, y: number]> {
      const r = main().getBoundingClientRect();
      const scale = r.width / (await layout()).width;
      return [r.left + (rect.x + rect.w / 2) * scale, r.top + (rect.y + rect.h / 2) * scale];
    }

    /** The slides on the disk, in order. */
    async function slides(): Promise<Array<Moving & { part: string; text: string }>> {
      const out = [];
      for (const { part, text } of await fileSlides(abs)) out.push({ part, text, ...read((await zipPart(abs, part))!) });
      return out;
    }

    function same(s: StepContext, what: string, now: Moving, transition: string, timing: string) {
      s.check(now.transition === transition, `${what}: the transition is as it was${now.transition === transition ? "" : `: ${parting(transition, now.transition)}`}`);
      s.check(now.timing === timing, `${what}: the animations are as expected (${now.moves.join(", ") || "none"})${now.timing === timing ? "" : `: ${parting(timing, now.timing)}`}`);
      s.check(!now.lost.length, `${what}: every animation has its shape${now.lost.length ? `, but not: ${now.lost.join(", ")}` : ""}`);
    }

    async function sound(s: StepContext) {
      s.check((await zipNames(abs)).includes(FILM), "the film is in the file");
      const v = await officeVerify(abs);
      s.check(!v.problems.length, `the Office verifier passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    }

    /** A double click in the middle of the line `text` of slide 1. */
    async function edit(text: string): Promise<HTMLTextAreaElement> {
      const line = (await layout()).texts.find((t) => t.slide === 0 && t.text.normalize("NFC") === text);
      if (!line) throw new Error(`no line “${text}” on slide 1`);
      const [x, y] = await middleOf(line.rect);
      const to = (type: string, target: EventTarget) => {
        const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") ? 1 : 0 };
        target.dispatchEvent(type.startsWith("pointer") ? new PointerEvent(type, { ...init, pointerId: 1, pointerType: "mouse", isPrimary: true }) : new MouseEvent(type, init));
      };
      await sleep(600);
      for (let i = 0; i < 2; i++) {
        to("pointerdown", main());
        to("mousedown", main());
        to("pointerup", window);
        to("mouseup", main());
        to("click", main());
        await sleep(40);
      }
      to("dblclick", main());
      const box = await waitFor(() => input(), "the typing textarea", 5000);
      if (box.value.normalize("NFC") !== text) throw new Error(`“${box.value}” is edited, not “${text}”`);
      return box;
    }

    const opened = await h.step(...STEPS[0], "On slide 1 a line of the body, a text box, a block and a film are animated, on slide 2 one shape, on slide 3 nothing. Opening writes nothing.", async (s) => {
      const p = await projectWith(h, "Slide motion QA", [["deck-motion-pptx", FILE]]);
      abs = p.abs(FILE);
      pid = p.project.id;
      original = current = await fileBytes(abs);
      await openFromTree(FILE);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(3, 20_000);
      const [one, two, three] = await slides();
      s.must(one.moves.join() === FIRST.join(), `slide 1 animates ${one.moves.join(", ")}`);
      s.must(two.moves.join() === SECOND.join(), `slide 2 animates ${two.moves.join(", ")}`);
      s.must(!three.moves.length && !three.transition && !three.timing, "slide 3 stands still");
      s.must(!!one.transition && !!two.transition && one.transition !== two.transition, "slides 1 and 2 have a transition of their own");
      s.must([one, two].every((x) => !x.lost.length), "every animation has its shape");
      await sound(s);
      s.check(sameBytes(await fileBytes(abs), original), "opening the deck wrote nothing");
      await s.shot();
    });
    if (!opened) {
      for (const [id, short] of STEPS.slice(1)) h.skip(id, short, "", `skipped: step ${STEPS[0][0]} failed`);
      return;
    }

    await h.step(...STEPS[1], `On slide 1, with the film and the button on it, Enter after "Một" and "${LINE}": the file has the line, and "Ba" is still the line that is animated.`, async (s) => {
      const was = await slides();
      const box = await edit("Một");
      box.setSelectionRange(box.value.length, box.value.length);
      press("Enter", {}, box);
      current = await written(abs, current, 3, "the new line");
      const next = await waitFor(() => (input()?.value === "" ? input() : null), "the new, empty line in edit mode", 5000);
      next.value = LINE;
      next.setSelectionRange(LINE.length, LINE.length);
      next.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: LINE.slice(-1) }));
      current = await written(abs, current, 3, "the text of the new line");
      press("Escape", {}, next);
      await waitFor(() => !input(), "edit mode to end", 5000);
      const now = await slides();
      s.check(now[0].text.normalize("NFC").includes(`Một ${LINE} Hai Ba`), `the body of slide 1 has the line (${now[0].text})`);
      s.check(now[0].moves.join() === FIRST.join(), `slide 1 animates the same as before (${now[0].moves.join(", ")})`);
      same(s, "slide 1", now[0], was[0].transition, oneLineDown(was[0]));
      same(s, "slide 2", now[1], was[1].transition, was[1].timing);
      await sound(s);
      await s.shot();
    });

    await h.step(...STEPS[2], `Right-click "${BLOCK}" and choose "Xoá": the block is gone with its own animation and nothing else moves differently.`, async (s) => {
      const was = await slides();
      const block = (await layout()).slides[0].shapes.find((x) => x.name.normalize("NFC") === BLOCK);
      s.must(!!block, "slide 1 has the block");
      const [x, y] = await middleOf(block!.rect);
      main().dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 2, buttons: 2 }));
      const item = await waitFor(() => document.querySelector<HTMLElement>('[data-item-id="shape-delete"]:not([disabled])'), "the menu item that deletes the shape", 5000);
      click(item);
      await frames(2);
      current = await written(abs, current, 3, "the deleted block");
      const now = await slides();
      s.check(!all(now[0].doc, "p:cNvPr").some((c) => c.getAttribute("name")?.normalize("NFC") === BLOCK), "the block is gone from slide 1");
      s.check(now[0].moves.join() === FIRST.filter((n) => n !== BLOCK).join(), `slide 1 still animates ${now[0].moves.join(", ")}`);
      same(s, "slide 1", now[0], was[0].transition, without(was[0], BLOCK));
      same(s, "slide 2", now[1], was[1].transition, was[1].timing);
      await sound(s);
      await s.shot();
    });

    await h.step(...STEPS[3], "Select slide 1 and press ⌘D: the copy has the same transition, the same animations and the film; slide 1 keeps its own.", async (s) => {
      const was = await slides();
      await pickThumb(0);
      await stripKey("d", { meta: true });
      current = await written(abs, current, 4, "the copy");
      const now = await slides();
      s.must(now.length === 4 && now[0].part === was[0].part && now[2].part === was[1].part, `the copy is slide 2 (${now.map((x) => x.part).join(", ")})`);
      same(s, "slide 1", now[0], was[0].transition, was[0].timing);
      same(s, "the copy", now[1], was[0].transition, was[0].timing);
      same(s, "the slide after it", now[2], was[1].transition, was[1].timing);
      const rels = (await zipPart(abs, `${now[1].part.replace("slides/", "slides/_rels/")}.rels`)) ?? "";
      s.check(/Target="[^"]*media1\.mp4"/.test(rels), "the copy leads to the film");
      await sound(s);
      await s.shot();
    });

    await h.step(...STEPS[4], "Select the copy and press ⌥↓: it stands after the next slide, and every slide moves as before.", async (s) => {
      const was = await slides();
      s.must(was.length === 4, `the deck has the copy (${was.length} slides)`);
      await pickThumb(1);
      await stripKey("ArrowDown", { alt: true });
      current = await written(abs, current, 4, "the move");
      const now = await slides();
      const want = [0, 2, 1, 3].map((i) => was[i]);
      s.check(now.map((x) => x.part).join() === want.map((x) => x.part).join(), `the copy is slide 3 (${now.map((x) => x.part).join(", ")})`);
      for (const w of want) {
        const n = now.find((x) => x.part === w.part);
        s.must(!!n, `${w.part} is in the deck`);
        same(s, w.part, n!, w.transition, w.timing);
      }
      s.check(thumb(2)?.getAttribute("aria-current") === "true", "the copy stays selected at its new place");
      await sound(s);
      await s.shot();
    });

    await h.step(...STEPS[5], "⌘Z once per write: the file is byte for byte the one that was opened.", async (s) => {
      s.must(!sameBytes(current, original), "there is something to take back");
      let presses = 0;
      while (!sameBytes(current, original) && presses < 8) {
        const root = viewer()!;
        (document.activeElement as HTMLElement | null)?.blur();
        root.focus({ preventScroll: true });
        press("z", { meta: true }, root);
        presses++;
        const before = current;
        current = await waitFor(async () => {
          const b = await fileBytes(abs);
          return sameBytes(b, before) ? null : b;
        }, `⌘Z ${presses} in the file`, 15_000);
        await stripShows((await fileSlides(abs)).length);
        await sleep(150);
      }
      s.check(sameBytes(current, original), `after ${presses} × ⌘Z the file is the original (${current.length} vs ${original.length} bytes)`);
      await sound(s);
      await s.shot();
    });
  },
};

export default scenario;
