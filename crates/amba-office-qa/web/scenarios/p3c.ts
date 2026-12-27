/**
 * Speaker notes, slide layout, replace picture and delete shape, on the synthetic deck
 * (`qa_fixture` "deck-pic-pptx": six 16:9 slides "Slide QA số 1–6", a picture on slide 3) and a
 * small PNG (`pic-png`) in the same project.
 *
 * Every step is a person's: text typed in the notes pane, the strip's right-click menu "Bố cục"
 * submenu, the picture's right-click menu "Thay ảnh…" (the project's PNG picked from the dialog)
 * and "Xoá", and ⌘Z. After every write the file on disk (slide parts, relationships, notes) and
 * the Office verifier (`qa_office_check`) are checked; ⌘Z takes the file back to the original bytes.
 */
import { click, frames, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import type { Harness, StepContext } from "../harness";
import { hostCan } from "../host";
import { fileSlides, pickThumb, stripShows, thumb, viewTestId, viewer, written } from "../slides";
import { texts } from "../slides";
import type { Scenario } from "../scenario";

const FILE = "desk/Deck.pptx";
const PNG = "desk/new.png";
const NOTES = "Ghi chú QA: nói chậm, dừng ở số liệu";

interface Shape {
  id: string;
  kind?: string;
  rect: { x: number; y: number; w: number; h: number };
}
interface Layout {
  width: number;
  slides: Array<{ shapes: Shape[] }>;
}

function menuAt(el: Element, x: number, y: number) {
  el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 2, buttons: 2 }));
}

const scenario: Scenario = {
  ref: "p3c",
  title: "Slide notes, layout, replace picture, delete shape",
  async run(h: Harness) {
    let abs = "";
    let pid = "";
    let original: Uint8Array = new Uint8Array();
    let current: Uint8Array = new Uint8Array();
    const verdicts: string[] = [];
    let verified = 0;

    const layout = () => hostCan("slideLayout")({ projectId: pid, path: FILE }, "vi") as Promise<Layout>;
    /** The `ppt/slides/_rels` text of the 1-based slide `n`, from the file on disk. */
    async function rels(n: number): Promise<string> {
      const part = (await fileSlides(abs))[n - 1].part;
      return (await zipPart(abs, part.replace("slides/", "slides/_rels/") + ".rels")) ?? "";
    }
    const layoutTarget = (r: string) => /Target="([^"]*slideLayout\d+\.xml)"/.exec(r)?.[1] ?? "";
    const mediaTargets = (r: string) => (r.match(/Target="[^"]*media\/[^"]*"/g) ?? []).join(",");
    const picShape = async (slide0: number) => (await layout()).slides[slide0].shapes.find((s) => s.kind === "picture");

    async function verify(s: StepContext, after: string) {
      const v = await officeVerify(abs);
      verified++;
      if (v.problems.length) verdicts.push(`${after}: ${v.problems.join("; ")}`);
      s.check(!v.problems.length, `qa_office_check passes after ${after}${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    }

    /** Right-click at the middle of a shape of the current slide; the menu item `id` clicked. */
    async function shapeMenu(shape: Shape, id: string) {
      const main = viewer()!.querySelector<HTMLElement>('[data-testid="slides-main"]')!;
      const r = main.getBoundingClientRect();
      const sc = r.width / (await layout()).width;
      menuAt(main, r.left + (shape.rect.x + shape.rect.w / 2) * sc, r.top + (shape.rect.y + shape.rect.h / 2) * sc);
      const item = await waitFor(() => document.querySelector<HTMLElement>(`[data-item-id="${id}"]`), `the menu item ${id}`, 5000);
      if (item.hasAttribute("disabled")) throw new Error(`the menu item ${id} is disabled`);
      click(item);
      await frames(2);
    }

    const ok = await h.step("p3c-1", "Speaker notes typed in the pane are saved", "Open the deck and type speaker notes for slide 1 in the pane under the slide: about half a second after the last key the file has them, and the Office verifier passes.", async (s) => {
      const p = await projectWith(h, "Slide props QA", [["deck-pic-pptx", FILE], ["pic-png", PNG]]);
      abs = p.abs(FILE);
      pid = p.project.id;
      await openFromTree(FILE);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(6, 20_000);
      original = await fileBytes(abs);
      current = original;
      const box = (await viewTestId("slides-notes-input")) as HTMLTextAreaElement;
      s.must(box.value === "", "the notes pane of slide 1 is empty and editable");
      box.focus();
      box.value = NOTES;
      box.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: "u" }));
      current = await written(abs, current, 6, "the speaker notes");
      const notes = (await zipPart(abs, "ppt/notesSlides/notesSlide1.xml")) ?? "";
      s.check(notes.includes(NOTES), `the notes slide in the file has the text (${notes.length} chars of XML)`);
      s.check((await fileSlides(abs)).length === 6, "the deck still has 6 slides");
      await verify(s, "notes");
      await s.shot();
    });
    if (!ok) {
      for (const [id, short] of [["p3c-2", "Layout from the strip menu"], ["p3c-3", "Replace picture"], ["p3c-4", "Delete shape"], ["p3c-5", "Reopen shows the changes"], ["p3c-6", "⌘Z restores the original bytes"], ["p3c-7", "qa_office_check after each write"]]) h.skip(id, short, "", "skipped: step p3c-1 failed");
      return;
    }

    await h.step("p3c-2", "Strip menu \"Bố cục\" changes the layout of slide 2", "Right-click the thumbnail of slide 2, open \"Bố cục\" and choose another layout: the slide's layout in the file changes, nothing else of the deck is lost.", async (s) => {
      const before = await rels(2);
      const target = layoutTarget(before);
      s.must(!!target, `slide 2 has a layout relationship (${target})`);
      const t = await waitFor(() => thumb(1), "thumbnail 2");
      const r = t.getBoundingClientRect();
      menuAt(t, r.left + r.width / 2, r.top + r.height / 2);
      const group = await waitFor(() => document.querySelector<HTMLElement>('[data-item-id="slide-layout"]'), "the layout item in the menu", 5000);
      const label = (group.textContent ?? "").trim();
      s.check(texts("slides_menu_layout").includes(label), `the item reads "${label}" (vi "Bố cục")`);
      click(group);
      const option = await waitFor(() => document.querySelector<HTMLElement>('[data-item-id^="slide-layout-"]:not([disabled])'), "a layout to choose", 5000);
      const picked = (option.textContent ?? "").trim();
      s.check(!!document.querySelector('[data-item-id^="slide-layout-"][aria-checked="true"]'), "the current layout is checked in the submenu");
      click(option);
      current = await written(abs, current, 6, "the new layout");
      const after = await rels(2);
      s.check(layoutTarget(after) !== "" && layoutTarget(after) !== target, `slide 2 uses another layout now (${target} -> ${layoutTarget(after)}, chose "${picked}")`);
      const slides = await fileSlides(abs);
      s.check(slides.map((x) => x.n).join() === "1,2,3,4,5,6", "the six slides are still in order");
      s.check(slides[1].text.includes("Slide QA số 2"), "slide 2 keeps its title");
      await verify(s, "layout");
      await s.shot();
    });

    await h.step("p3c-3", "Shape menu \"Thay ảnh…\" replaces the picture", "Select slide 3, right-click the picture and choose \"Thay ảnh…\", then pick the PNG in the dialog: the picture is the new image, in the same place.", async (s) => {
      await pickThumb(2);
      const pic = await picShape(2);
      s.must(!!pic, "slide 3 has a picture");
      const before = await rels(3);
      s.must(mediaTargets(before) !== "", `slide 3 relates to a media part (${mediaTargets(before)})`);
      const was = (await layout()).slides[2].shapes.length;
      await hostCan("pickPicture")(PNG, () => shapeMenu(pic!, "shape-replace-image"), () => s.shot("picker"));
      current = await written(abs, current, 6, "the replaced picture");
      const after = await rels(3);
      s.check(mediaTargets(after) !== "" && mediaTargets(after) !== mediaTargets(before), `slide 3 relates to a different media part (${mediaTargets(before)} -> ${mediaTargets(after)})`);
      const now = await picShape(2);
      s.check(!!now, "slide 3 still has its picture");
      s.check(!!now && Math.abs(now.rect.w - pic!.rect.w) < 2 && Math.abs(now.rect.h - pic!.rect.h) < 2, `the picture keeps its frame (${now ? `${Math.round(now.rect.w)}×${Math.round(now.rect.h)}` : "none"} vs ${Math.round(pic!.rect.w)}×${Math.round(pic!.rect.h)})`);
      s.check((await layout()).slides[2].shapes.length === was, "no shape was added or lost");
      await verify(s, "replace image");
      await s.shot();
    });

    await h.step("p3c-4", "Shape menu \"Xoá\" deletes the shape", "Right-click the picture on slide 3 and choose \"Xoá\": the picture is gone from the slide in the file, the rest of the slide stays.", async (s) => {
      await pickThumb(2);
      const pic = await picShape(2);
      s.must(!!pic, "slide 3 has its picture");
      const was = (await layout()).slides[2].shapes.length;
      await shapeMenu(pic!, "shape-delete");
      current = await written(abs, current, 6, "the deleted shape");
      s.check(!(await picShape(2)), "the picture is gone from slide 3");
      s.check((await layout()).slides[2].shapes.length === was - 1, "exactly one shape less");
      const slides = await fileSlides(abs);
      s.check(slides[2].text.includes("Slide QA số 3"), "the slide keeps its title");
      await verify(s, "delete shape");
      await s.shot();
    });

    await h.step("p3c-5", "Reopening the deck shows the changes", "A fresh read of the file on disk (what a reopened tab shows): the notes of slide 1, the new layout of slide 2 and the missing picture of slide 3 are there.", async (s) => {
      // The host reads the file from disk for each view, as a reopened tab does.
      const l = await layout();
      s.check(!l.slides[2].shapes.some((x) => x.kind === "picture"), "a fresh read of the file: no picture on slide 3");
      await pickThumb(0);
      await sleep(400);
      const box = viewer()?.querySelector<HTMLTextAreaElement>('[data-testid="slides-notes-input"]');
      s.check(box?.value === NOTES, `the notes pane of slide 1 shows the typed notes ("${box?.value ?? ""}")`);
      s.check(sameBytes(await fileBytes(abs), current), "the file on disk is the last written one");
      await s.shot();
    });

    await h.step("p3c-6", "⌘Z restores the original bytes", "⌘Z once per saved step: the file is byte-identical to the original again.", async (s) => {
      const root = viewer()!;
      let presses = 0;
      while (!sameBytes(current, original) && presses < 8) {
        (document.activeElement as HTMLElement | null)?.blur();
        root.focus({ preventScroll: true });
        press("z", { meta: true }, root);
        presses++;
        current = await written(abs, current, 6, `⌘Z ${presses}`);
        await verify(s, `⌘Z ${presses}`);
      }
      s.check(sameBytes(current, original), `after ${presses} × ⌘Z the file is byte-identical to the original (${current.length} vs ${original.length} bytes)`);
      s.check(!!(await picShape(2)), "the picture of slide 3 is back");
      await s.shot();
    });

    await h.step("p3c-7", "qa_office_check passes after each write", "After every write above (notes, layout, replace image, delete shape, each ⌘Z) the Office verifier passes on the file on disk.", async (s) => {
      s.must(verified > 0, `the verifier ran ${verified} times`);
      s.check(!verdicts.length, verdicts.length ? `verifier problems: ${verdicts.join(" | ")}` : "the verifier passed after every write");
    });
  },
};

export default scenario;
