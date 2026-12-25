/**
 * Move, resize and rotate a shape on a slide, on the synthetic deck
 * (`qa_fixture` "deck-pic-pptx": six 16:9 slides, a picture on slide 3).
 *
 * Every step is a person's, with real pointer and key events on the viewer: a click selects the
 * picture, dragging its box moves it, dragging the south-east handle resizes it, dragging the
 * rotate handle turns it, the arrow keys nudge it, and ⌘Z takes each write back. After every
 * write the picture's `a:xfrm` in the file on disk (offset, size, rotation), the layout the
 * viewer reads and the Office verifier (`qa_office_check`) are checked.
 */
import { frames, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import type { Harness, StepContext } from "../harness";
import { hostCan } from "../host";
import { fileSlides, inView, pickThumb, stripShows, viewer, written } from "../slides";
import type { Scenario } from "../scenario";

const FILE = "desk/Deck.pptx";
const EMU = 12700;

interface Shape {
  id: string;
  kind?: string;
  rect: { x: number; y: number; w: number; h: number };
  frame?: { x: number; y: number; w: number; h: number } | null;
  rot?: number;
}
interface Layout {
  width: number;
  slides: Array<{ shapes: Shape[] }>;
}
interface Xfrm {
  x: number;
  y: number;
  cx: number;
  cy: number;
  rot: number;
}

const near = (a: number, b: number, d = 3) => Math.abs(a - b) <= d;
/** Rotation in 60 000ths of a degree, within a tenth of a degree (the pointer is not exact). */
const nearRot = (a: number, b: number) => Math.abs(a - b) <= 6000;

const scenario: Scenario = {
  ref: "p3-shape-xfrm",
  title: "Move, resize and rotate a shape on a slide",
  async run(h: Harness) {
    let abs = "";
    let pid = "";
    let original: Uint8Array = new Uint8Array();
    let current: Uint8Array = new Uint8Array();
    const verdicts: string[] = [];
    let verified = 0;
    let before: Xfrm = { x: 0, y: 0, cx: 0, cy: 0, rot: 0 };
    let first: Xfrm = before;

    const layout = () => hostCan("slideLayout")({ projectId: pid, path: FILE }, "vi") as Promise<Layout>;
    const picShape = async () => (await layout()).slides[2].shapes.find((s) => s.kind === "picture");
    /** The picture's `a:xfrm` in the slide part of the file on disk. */
    async function xfrm(): Promise<Xfrm> {
      const part = (await fileSlides(abs))[2].part;
      const xml = (await zipPart(abs, part)) ?? "";
      const pic = /<p:pic>[\s\S]*?<\/p:pic>/.exec(xml)?.[0] ?? "";
      const m = /<a:xfrm([^>]*)><a:off x="(-?\d+)" y="(-?\d+)"\/><a:ext cx="(\d+)" cy="(\d+)"\/>/.exec(pic);
      if (!m) throw new Error(`no a:xfrm in the picture: ${pic.slice(0, 300)}`);
      const rot = /rot="(-?\d+)"/.exec(m[1])?.[1];
      return { x: +m[2], y: +m[3], cx: +m[4], cy: +m[5], rot: rot ? +rot : 0 };
    }
    const same = (a: Xfrm, b: Xfrm) => near(a.x, b.x) && near(a.y, b.y) && near(a.cx, b.cx) && near(a.cy, b.cy) && nearRot(a.rot, b.rot);
    const show = (a: Xfrm) => `x ${a.x} y ${a.y} cx ${a.cx} cy ${a.cy} rot ${a.rot}`;

    async function verify(s: StepContext, after: string) {
      const v = await officeVerify(abs);
      verified++;
      if (v.problems.length) verdicts.push(`${after}: ${v.problems.join("; ")}`);
      s.check(!v.problems.length, `qa_office_check passes after ${after}${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    }

    const main = () => viewer()!.querySelector<HTMLElement>('[data-testid="slides-main"]')!;
    /** CSS px per slide point. */
    async function scale() {
      return main().getBoundingClientRect().width / (await layout()).width;
    }
    function pointer(type: string, x: number, y: number, target: EventTarget, shift = false) {
      const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") || type.endsWith("move") ? 1 : 0, pointerId: 1, pointerType: "mouse", isPrimary: true, shiftKey: shift };
      target.dispatchEvent(new (type.startsWith("pointer") ? PointerEvent : MouseEvent)(type, init));
    }
    const centerOf = (el: Element) => {
      const r = el.getBoundingClientRect();
      return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
    };
    /** A drag as the WebView sends it: down on `el`, moves on the window, up. */
    async function dragFrom(el: Element, dx: number, dy: number, shift = false) {
      const from = centerOf(el);
      pointer("pointerdown", from.x, from.y, el, shift);
      pointer("mousedown", from.x, from.y, el, shift);
      for (let i = 1; i <= 6; i++) {
        pointer("pointermove", from.x + (dx * i) / 6, from.y + (dy * i) / 6, window, shift);
        await frames(1);
      }
      pointer("pointerup", from.x + dx, from.y + dy, window, shift);
      pointer("mouseup", from.x + dx, from.y + dy, el, shift);
      await frames(2);
    }
    const box = () => inView("slide-xfrm-box");
    const handle = (name: string) => inView(name === "rot" ? "slide-xfrm-rotate" : `slide-xfrm-handle-${name}`);

    const ok = await h.step("p3x-1", "Clicking a picture shows its selection box", "Open the deck, go to slide 3 and click the picture: a box with 8 resize handles and a rotate handle is on it.", async (s) => {
      const p = await projectWith(h, "Shape xfrm QA", [["deck-pic-pptx", FILE]]);
      abs = p.abs(FILE);
      pid = p.project.id;
      await openFromTree(FILE);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(6, 20_000);
      original = await fileBytes(abs);
      current = original;
      await pickThumb(2);
      const pic = await picShape();
      s.must(!!pic?.frame, "slide 3 has a picture with a frame in the layout");
      before = await xfrm();
      first = before;
      s.check(near(before.x, pic!.frame!.x * EMU) && near(before.cx, pic!.frame!.w * EMU), `the layout frame is the file's (${show(before)})`);
      const sc = await scale();
      const r = main().getBoundingClientRect();
      pointer("pointerdown", r.left + (pic!.rect.x + pic!.rect.w / 2) * sc, r.top + (pic!.rect.y + pic!.rect.h / 2) * sc, main());
      pointer("pointerup", r.left + (pic!.rect.x + pic!.rect.w / 2) * sc, r.top + (pic!.rect.y + pic!.rect.h / 2) * sc, window);
      await waitFor(() => box(), "the selection box", 5000);
      s.check(["nw", "n", "ne", "e", "se", "s", "sw", "w"].every((n) => !!handle(n)), "8 resize handles are on the box");
      s.check(!!handle("rot"), "the rotate handle is on the box");
      await s.shot();
    });
    if (!ok) {
      for (const [id, short] of [["p3x-2", "Drag moves"], ["p3x-3", "Corner resizes"], ["p3x-4", "Rotate handle turns"], ["p3x-5", "Arrow keys nudge"], ["p3x-6", "Reopen shows the values"], ["p3x-7", "⌘Z restores each step"], ["p3x-8", "qa_office_check after each write"]]) h.skip(id, short, "", "skipped: step p3x-1 failed");
      return;
    }

    await h.step("p3x-2", "Dragging the box moves the picture", "Drag the picture 60 points right and 40 down: it moves there on release (one write); its size is kept and no text edit starts.", async (s) => {
      const sc = await scale();
      await dragFrom(box()!, 60 * sc, 40 * sc);
      current = await written(abs, current, 6, "the moved picture");
      const now = await xfrm();
      s.check(near(now.x, before.x + 60 * EMU, 8) && near(now.y, before.y + 40 * EMU, 8), `the offset moved by 60 and 40 points (${show(before)} -> ${show(now)})`);
      s.check(near(now.cx, before.cx) && near(now.cy, before.cy) && now.rot === 0, "the size and rotation are unchanged");
      s.check(!inView("slide-typing"), "no text edit started");
      s.check(!!box(), "the picture stays selected");
      before = now;
      await verify(s, "move");
      await s.shot();
    });

    await h.step("p3x-3", "Dragging the south-east handle resizes the picture", "Drag the bottom-right handle 30 points right and 20 down: the picture is that much larger, its top-left corner stays.", async (s) => {
      const sc = await scale();
      await dragFrom(handle("se")!, 30 * sc, 20 * sc);
      current = await written(abs, current, 6, "the resized picture");
      const now = await xfrm();
      s.check(near(now.cx, before.cx + 30 * EMU, 8) && near(now.cy, before.cy + 20 * EMU, 8), `the size grew by 30 and 20 points (${show(before)} -> ${show(now)})`);
      s.check(near(now.x, before.x) && near(now.y, before.y), "the top-left corner stayed");
      before = now;
      await verify(s, "resize");
      await s.shot();
    });

    await h.step("p3x-4", "Dragging the rotate handle turns the picture", "Drag the round handle above the picture to the right of its centre: the picture is turned a quarter turn (90°) and keeps its box.", async (s) => {
      const c = centerOf(box()!);
      const hd = centerOf(handle("rot")!);
      const radius = Math.hypot(hd.x - c.x, hd.y - c.y);
      await dragFrom(handle("rot")!, c.x + radius - hd.x, c.y - hd.y);
      current = await written(abs, current, 6, "the rotated picture");
      const now = await xfrm();
      s.check(nearRot(now.rot, 90 * 60000), `the file has rot="${now.rot}" (a quarter turn is 5400000, to a tenth of a degree)`);
      s.check(near(now.x, before.x) && near(now.y, before.y) && near(now.cx, before.cx) && near(now.cy, before.cy), "the box (offset and size) is unchanged");
      const pic = await picShape();
      s.check(Math.abs((pic?.rot ?? 0) - 90) < 0.1, `the layout reads the rotation as ${pic?.rot}°`);
      before = now;
      await verify(s, "rotate");
      await s.shot();
    });

    await h.step("p3x-5", "Arrow keys nudge the picture", "With the picture selected, press Shift+→ then →: one second later the picture is 11 points to the right.", async (s) => {
      const root = viewer()!;
      root.focus({ preventScroll: true });
      press("ArrowRight", { shift: true }, root);
      press("ArrowRight", {}, root);
      current = await written(abs, current, 6, "the nudged picture");
      const now = await xfrm();
      s.check(near(now.x, before.x + 11 * EMU, 8) && near(now.y, before.y, 3), `the picture moved 11 points right in one write (${show(before)} -> ${show(now)})`);
      s.check(now.rot === before.rot, "the rotation is kept");
      before = now;
      await verify(s, "nudge");
      await s.shot();
    });

    await h.step("p3x-6", "A fresh read of the file shows the values", "What a reopened tab shows: the layout read again from the file has the picture's offset, size and rotation as written.", async (s) => {
      const f = await xfrm();
      const pic = await picShape();
      s.must(!!pic?.frame, "the picture is in the fresh layout");
      s.check(near(pic!.frame!.x * EMU, f.x, 20) && near(pic!.frame!.y * EMU, f.y, 20), `the offset is ${f.x}, ${f.y} EMU`);
      s.check(near(pic!.frame!.w * EMU, f.cx, 20) && near(pic!.frame!.h * EMU, f.cy, 20), `the size is ${f.cx} x ${f.cy} EMU`);
      s.check(Math.abs((pic!.rot ?? 0) - 90) < 0.1 && nearRot(f.rot, 5400000), `the rotation is 90° (${pic!.rot}°, rot="${f.rot}")`);
      s.check(sameBytes(await fileBytes(abs), current), "the file on disk is the last written one");
      await pickThumb(0);
      await sleep(300);
      await pickThumb(2);
      await sleep(300);
      s.check(!!(await picShape()), "slide 3 shows its picture again");
    });

    await h.step("p3x-7", "⌘Z restores each step, back to the original", "⌘Z four times: the nudge, the rotation, the resize and the move are undone one by one; the file is byte-identical to the original and the picture is back where it was.", async (s) => {
      const root = viewer()!;
      const wants: Xfrm[] = [];
      let presses = 0;
      while (!sameBytes(current, original) && presses < 6) {
        (document.activeElement as HTMLElement | null)?.blur();
        root.focus({ preventScroll: true });
        press("z", { meta: true }, root);
        presses++;
        current = await written(abs, current, 6, `⌘Z ${presses}`);
        wants.push(await xfrm());
        await verify(s, `⌘Z ${presses}`);
      }
      s.check(presses === 4, `four ⌘Z undo the four writes (${presses})`);
      s.check(wants.length > 1 && wants[wants.length - 2].rot === 0, "after the third ⌘Z the picture is upright again");
      s.check(sameBytes(current, original), `the file is byte-identical to the original (${current.length} vs ${original.length} bytes)`);
      const pic = await picShape();
      s.check(!!pic && pic.rot === 0, "the layout shows the picture upright");
      s.check(same(await xfrm(), first), `the picture is back at its first place (${show(await xfrm())} vs ${show(first)})`);
      await s.shot();
    });

    await h.step("p3x-8", "qa_office_check passes after each write", "After every write above (move, resize, rotate, nudge, each ⌘Z) the Office verifier passes on the file on disk.", async (s) => {
      s.must(verified > 0, `the verifier ran ${verified} times`);
      s.check(!verdicts.length, verdicts.length ? `verifier problems: ${verdicts.join(" | ")}` : "the verifier passed after every write");
    });
  },
};

export default scenario;
