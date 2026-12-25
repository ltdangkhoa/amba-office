/**
 * A picture moved with an arrow key, and the slide view left at once: the deck closed, another slide
 * shown, the next shape selected. On the synthetic deck (`qa_fixture` "deck-pic-pptx": six 16:9
 * slides, a picture on slide 3); every place is read back from the file on disk.
 */
import { press, sleep, testId, waitFor } from "../dom";
import { closeFile, fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import type { Harness, StepContext } from "../harness";
import { hostCan } from "../host";
import type { Scenario } from "../scenario";
import { fileSlides, inView, pickThumb, stripShows, viewer, written } from "../slides";

const FILE = "desk/Deck.pptx";
const EMU = 12700;
/** An arrow key's move is written this long after the last key, ms. */
const WAIT_MS = 350;

interface Shape {
  id: string;
  kind?: string;
  rect: { x: number; y: number; w: number; h: number };
  frame?: { x: number; y: number; w: number; h: number } | null;
}
interface Layout {
  width: number;
  slides: Array<{ shapes: Shape[] }>;
}

const near = (a: number, b: number, d = 0.05) => Math.abs(a - b) <= d;

const scenario: Scenario = {
  ref: "p-arrow-moves",
  title: "A move with the arrow keys is written to its own shape before the view goes on",
  async run(h: Harness) {
    let abs = "";
    let pid = "";
    let bytes: Uint8Array = new Uint8Array();

    const layout = () => hostCan("slideLayout")({ projectId: pid, path: FILE }, "vi") as Promise<Layout>;
    /** The picture's x in the slide part of the file, points. */
    async function pictureX(): Promise<number> {
      const xml = (await zipPart(abs, (await fileSlides(abs))[2].part)) ?? "";
      const x = /<a:off x="(-?\d+)"/.exec(/<p:pic>[\s\S]*?<\/p:pic>/.exec(xml)?.[0] ?? "")?.[1];
      if (!x) throw new Error("no place of the picture in the file");
      return Number(x) / EMU;
    }
    /** What moved or changed its size from `a` to `b`: slide, shape, by how much (points). */
    function changed(a: Layout, b: Layout) {
      return b.slides.flatMap((s, i) =>
        s.shapes.flatMap((x) => {
          const was = a.slides[i]?.shapes.find((y) => y.id === x.id)?.frame;
          if (!was || !x.frame) return [];
          const d = [x.frame.x - was.x, x.frame.y - was.y, x.frame.w - was.w, x.frame.h - was.h];
          return d.every((v) => near(v, 0)) ? [] : [{ slide: i + 1, kind: x.kind, by: d.map((v) => Math.round(v * 10) / 10) }];
        }),
      );
    }
    async function selectPicture() {
      await pickThumb(2);
      const l = await layout();
      const pic = l.slides[2].shapes.find((x) => x.kind === "picture");
      if (!pic) throw new Error("slide 3 has no picture");
      const main = viewer()!.querySelector<HTMLElement>('[data-testid="slides-main"]')!;
      const r = main.getBoundingClientRect();
      const s = r.width / l.width;
      const at = { bubbles: true, cancelable: true, composed: true, clientX: r.left + (pic.rect.x + pic.rect.w / 2) * s, clientY: r.top + (pic.rect.y + pic.rect.h / 2) * s, button: 0, pointerId: 1, pointerType: "mouse", isPrimary: true };
      main.dispatchEvent(new PointerEvent("pointerdown", { ...at, buttons: 1 }));
      window.dispatchEvent(new PointerEvent("pointerup", at));
      await waitFor(() => inView("slide-xfrm-box"), "the selection box", 5000);
      viewer()!.focus({ preventScroll: true });
    }
    const key = (k: string) => press(k, {}, viewer()!);
    async function good(s: StepContext) {
      const v = await officeVerify(abs);
      s.check(!v.problems.length, `qa_office_check passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    }

    await h.step("pam-1", "Close at once", "Select the picture on slide 3, press → and close the file at once: the picture is one point further right in the file.", async (s) => {
      const p = await projectWith(h, "Arrow moves QA", [["deck-pic-pptx", FILE]]);
      abs = p.abs(FILE);
      pid = p.project.id;
      await openFromTree(FILE);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(6, 20_000);
      bytes = await fileBytes(abs);
      const [was, x] = [await layout(), await pictureX()];
      await selectPicture();
      const t = performance.now();
      key("ArrowRight");
      const closed = closeFile(FILE);
      await waitFor(() => !viewer(), "the viewer closed", 5000);
      const ms = Math.round(performance.now() - t);
      s.must(ms < WAIT_MS, `the viewer was gone before the move is written by itself (${ms} ms)`);
      await closed;
      await sleep(1500);
      const now = await fileBytes(abs);
      s.check(!sameBytes(now, bytes), "the file was written");
      bytes = now;
      s.check(near(await pictureX(), x + 1), `the picture is at ${await pictureX()} points in the file (${x} before)`);
      const d = changed(was, await layout());
      s.check(JSON.stringify(d) === JSON.stringify([{ slide: 3, kind: "picture", by: [1, 0, 0, 0] }]), `nothing else moved: ${JSON.stringify(d)}`);
      await good(s);
    });

    await h.step("pam-2", "Another slide at once", "Open it again, select the picture, press → and then Page Down at once: the picture of slide 3 moved, nothing on slide 4.", async (s) => {
      if (!viewer()) await openFromTree(FILE);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(6, 20_000);
      await selectPicture();
      const was = await layout();
      key("ArrowRight");
      key("PageDown");
      bytes = await written(abs, bytes, 6, "the moved picture");
      s.check(viewer()!.querySelector('[data-testid="slides-main"]')?.getAttribute("data-slide") === "3", "slide 4 is shown");
      const d = changed(was, await layout());
      s.check(JSON.stringify(d) === JSON.stringify([{ slide: 3, kind: "picture", by: [1, 0, 0, 0] }]), `only the picture moved: ${JSON.stringify(d)}`);
      await good(s);
      await s.shot();
    });

    await h.step("pam-3", "The next shape at once", "Select the picture, press →, Tab and ↓: the picture is one point further right, the next shape one point further down, and both keep their sizes.", async (s) => {
      await selectPicture();
      const was = await layout();
      key("ArrowRight");
      key("Tab");
      key("ArrowDown");
      bytes = await written(abs, bytes, 6, "the moved picture");
      await sleep(1500);
      bytes = await fileBytes(abs);
      const d = changed(was, await layout());
      const other = d.filter((x) => x.kind !== "picture");
      s.check(JSON.stringify(d.filter((x) => x.kind === "picture")) === JSON.stringify([{ slide: 3, kind: "picture", by: [1, 0, 0, 0] }]), `the picture moved right: ${JSON.stringify(d)}`);
      s.check(other.length === 1 && other[0].slide === 3 && JSON.stringify(other[0].by) === "[0,1,0,0]", "the next shape moved down from its own place, with its own size");
      await good(s);
      await s.shot();
    });

    await h.step("pam-4", "⌘Z at once", "Select the picture, press → and ⌘Z at once: the picture is where it was, and the file is as it was.", async (s) => {
      await selectPicture();
      key("ArrowRight");
      press("z", { meta: true }, viewer()!);
      await sleep(1200);
      s.check(sameBytes(await fileBytes(abs), bytes), "nothing was written, and nothing older was undone");
    });
  },
};

export default scenario;
