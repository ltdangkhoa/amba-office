/**
 * Reach a covered shape, reorder it and copy it to another slide, on the
 * synthetic deck (`qa_fixture` "deck-pic-pptx": six 16:9 slides) and a small PNG (`pic-png`).
 *
 * A picture is inserted and a chart centred over it, so the picture cannot be clicked. Every step
 * is a person's: a click, ⌥-click, Tab and Shift+Tab to select, ⌘⇧] and ⌘[ and the right-click
 * "Sắp xếp" submenu to reorder, ⌘C on slide 1 and ⌘V on slide 2 to copy, ⌘Z. After every write the
 * Office verifier (`qa_office_check`) is run on the file; ⌘Z once per write takes the file back
 * to the original bytes.
 */
import { click, frames, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import type { Harness, StepContext } from "../harness";
import { hostCan } from "../host";
import { inView, pickThumb, stripShows, viewer, written } from "../slides";
import type { Scenario } from "../scenario";

const FILE = "desk/Deck.pptx";
const PNG = "desk/new.png";

interface Shape {
  id: string;
  element?: string;
  rect: { x: number; y: number; w: number; h: number };
}
interface Layout {
  width: number;
  height: number;
  slides: Array<{ shapes: Shape[] }>;
}

const scenario: Scenario = {
  ref: "p-arrange",
  title: "Reach a covered shape, reorder it, copy it to another slide",
  async run(h: Harness) {
    let abs = "";
    let pid = "";
    let original: Uint8Array = new Uint8Array();
    let current: Uint8Array = new Uint8Array();
    const verdicts: string[] = [];

    const layout = () => hostCan("slideLayout")({ projectId: pid, path: FILE }, "vi") as Promise<Layout>;
    const shapesOf = async (slide: number, element: string) => (await layout()).slides[slide].shapes.filter((s) => s.element === element);
    /** Both are there and `a` is under `b`. */
    const under = (ord: string[], a: string, b: string) => ord.includes(a) && ord.indexOf(a) < ord.indexOf(b);
    let verified = 0;
    const order = async (slide: number) => (await layout()).slides[slide].shapes.map((s) => s.id);
    const main = () => viewer()!.querySelector<HTMLElement>('[data-testid="slides-main"]')!;

    async function verify(s: StepContext, after: string) {
      const v = await officeVerify(abs);
      verified++;
      if (v.problems.length) verdicts.push(`${after}: ${v.problems.join("; ")}`);
      s.check(!v.problems.length, `qa_office_check passes after ${after}${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    }
    /** The client point at the middle of a shape. */
    async function middle(shape: Shape) {
      const l = await layout();
      const r = main().getBoundingClientRect();
      const sc = r.width / l.width;
      return { x: r.left + (shape.rect.x + shape.rect.w / 2) * sc, y: r.top + (shape.rect.y + shape.rect.h / 2) * sc };
    }
    function pointer(type: string, x: number, y: number, target: EventTarget, alt = false) {
      const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") ? 1 : 0, pointerId: 1, pointerType: "mouse", isPrimary: true, altKey: alt };
      target.dispatchEvent(new (type.startsWith("pointer") ? PointerEvent : MouseEvent)(type, init));
    }
    /** A click (or ⌥-click) on the slide at a client point; on the selection's box when it covers the point. */
    async function clickAt(p: { x: number; y: number }, alt = false) {
      const box = inView("slide-xfrm-box");
      const target = alt && box ? box : main();
      pointer("pointerdown", p.x, p.y, target, alt);
      pointer("pointerup", p.x, p.y, window, alt);
      await frames(3);
    }
    /** Whether the selection box sits on `shape`. */
    async function selectionIs(shape: Shape) {
      const box = inView("slide-xfrm-box");
      if (!box) return false;
      const b = box.getBoundingClientRect();
      const p = await middle(shape);
      return Math.abs(b.left + b.width / 2 - p.x) < 4 && Math.abs(b.top + b.height / 2 - p.y) < 4;
    }
    const focusRoot = () => {
      (document.activeElement as HTMLElement | null)?.blur();
      const root = viewer()!;
      root.focus({ preventScroll: true });
      return root;
    };
    const key = async (k: string, m: { meta?: boolean; shift?: boolean } = {}) => {
      press(k, m, focusRoot());
      await frames(3);
    };
    async function arrangeMenu(shape: Shape, item: string) {
      const p = await middle(shape);
      main().dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 2, buttons: 2 }));
      click(await waitFor(() => document.querySelector<HTMLElement>('[data-item-id="shape-arrange"]'), "the Sắp xếp item", 5000));
      const sub = await waitFor(() => document.querySelector<HTMLElement>(`[data-item-id="${item}"]`), `the menu item ${item}`, 5000);
      if (sub.hasAttribute("disabled")) throw new Error(`the menu item ${item} is disabled`);
      click(sub);
      await frames(2);
    }
    const openInsert = async () => {
      click(await testId("slides-insert", viewer()!, 5000));
      await testId("slides-insert-menu", viewer()!, 5000);
    };

    const ok = await h.step("pz-1", "A chart inserted over a picture hides it from clicks", "Open the deck, insert the PNG (Chèn → Ảnh…) and then a column chart (Chèn → Biểu đồ): both are centred, so the chart lies over the picture. A click at the middle selects the chart, not the picture.", async (s) => {
      const p = await projectWith(h, "Arrange QA", [["deck-pic-pptx", FILE], ["pic-png", PNG]]);
      abs = p.abs(FILE);
      pid = p.project.id;
      await openFromTree(FILE);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(6, 20_000);
      original = await fileBytes(abs);
      current = original;
      await pickThumb(0);
      await openInsert();
      await hostCan("pickPicture")(PNG, async () => click(await testId("slides-insert-picture", viewer()!, 5000)));
      current = await written(abs, current, 6, "the inserted picture");
      await verify(s, "insert picture");
      await openInsert();
      click(await testId("slides-insert-chart-column", viewer()!, 5000));
      current = await written(abs, current, 6, "the inserted chart");
      await verify(s, "insert chart");
      const pics = await shapesOf(0, "picture");
      const charts = await shapesOf(0, "chart");
      s.must(pics.length >= 1 && charts.length === 1, `a picture and a chart on slide 1 (${pics.length}, ${charts.length})`);
      const pic = pics[pics.length - 1];
      const chart = charts[0];
      const ord = await order(0);
      s.check(under(ord, pic.id, chart.id), "the chart is above the picture in the z-order");
      const c = await middle(pic);
      await clickAt({ x: c.x, y: c.y });
      s.check(await selectionIs(chart), "a click at the middle of the picture selects the chart");
      await s.shot();
    });
    if (!ok) {
      for (const [id, short] of [["pz-2", "Alt-click and Tab"], ["pz-3", "Front and back by key"], ["pz-4", "Sắp xếp menu"], ["pz-5", "Copy to slide 2"], ["pz-6", "Reopen"], ["pz-7", "⌘Z"], ["pz-8", "Verifier"]]) h.skip(id, short, "", "skipped: step pz-1 failed");
      return;
    }

    const pictureAndChart = async () => {
      const pics = await shapesOf(0, "picture");
      return { pic: pics[pics.length - 1], chart: (await shapesOf(0, "chart"))[0] };
    };

    await h.step("pz-2", "⌥-click and Shift+Tab reach the picture under the chart", "With the chart selected, ⌥-click at the same point selects the picture beneath it; Tab goes to the next shape and Shift+Tab back. No write is made.", async (s) => {
      const { pic, chart } = await pictureAndChart();
      const c = await middle(pic);
      await clickAt(c, true);
      s.check(await selectionIs(pic), "⌥-click at the middle selects the picture under the chart");
      await key("Tab");
      s.check(await selectionIs(chart), "Tab goes to the chart (the next shape in z-order)");
      await key("Tab", { shift: true });
      s.check(await selectionIs(pic), "Shift+Tab goes back to the picture");
      s.check(sameBytes(await fileBytes(abs), current), "selecting writes nothing");
      await s.shot();
    });

    await h.step("pz-3", "⌘⇧] brings the picture in front of the chart, ⌘[ moves it back a layer", "With the picture selected, ⌘⇧] puts it above the chart (one write); ⌘[ puts it one layer back, under the chart again (one write).", async (s) => {
      const { pic, chart } = await pictureAndChart();
      await key("]", { meta: true, shift: true });
      current = await written(abs, current, 6, "the picture brought to front");
      let ord = await order(0);
      s.check(ord[ord.length - 1] === pic.id, `the picture is on top (${ord.join(",")})`);
      await verify(s, "bring to front");
      await key("[", { meta: true });
      current = await written(abs, current, 6, "the picture sent back one layer");
      ord = await order(0);
      s.check(under(ord, pic.id, chart.id) && ord[ord.length - 1] === chart.id, `the chart is above the picture again (${ord.join(",")})`);
      await verify(s, "send backward");
      await s.shot();
    });

    await h.step("pz-4", "Right-click → Sắp xếp → Đưa xuống một lớp puts the chart under the picture", "Right-click the chart, open Sắp xếp and choose Đưa xuống một lớp: the picture is now above the chart and a click at the middle selects the picture.", async (s) => {
      const { pic, chart } = await pictureAndChart();
      await arrangeMenu(chart, "shape-arrange-backward");
      current = await written(abs, current, 6, "the chart sent back");
      const ord = await order(0);
      s.check(under(ord, chart.id, pic.id), `the picture is above the chart (${ord.join(",")})`);
      await verify(s, "Sắp xếp menu");
      await clickAt(await middle(pic));
      s.check(await selectionIs(pic), "a click at the middle now selects the picture");
      await s.shot();
    });

    let slide2Pictures = 0;
    await h.step("pz-5", "⌘C on slide 1 and ⌘V on slide 2 paste the picture", "With the picture selected press ⌘C (nothing is written), open slide 2 and press ⌘V: slide 2 has a picture more, with its own id, selected; slide 1 is unchanged.", async (s) => {
      const { pic } = await pictureAndChart();
      const orderBefore = await order(0);
      slide2Pictures = (await shapesOf(1, "picture")).length;
      await key("c", { meta: true });
      s.check(sameBytes(await fileBytes(abs), current), "⌘C writes nothing");
      await pickThumb(1);
      await key("v", { meta: true });
      current = await written(abs, current, 6, "the pasted picture");
      const pics2 = await shapesOf(1, "picture");
      s.check(pics2.length === slide2Pictures + 1, `slide 2 has one picture more (${slide2Pictures} -> ${pics2.length})`);
      s.check(JSON.stringify(await order(0)) === JSON.stringify(orderBefore), "slide 1 is unchanged");
      s.check(await selectionIs(pics2[pics2.length - 1]), "the pasted picture is selected");
      const a = pic.rect;
      const b = pics2[pics2.length - 1].rect;
      s.check(Math.abs(a.x - b.x) < 1 && Math.abs(a.w - b.w) < 1, "the copy keeps the picture's place and size");
      await verify(s, "paste on slide 2");
      await s.shot();
    });

    await h.step("pz-6", "Reopening the deck shows the order and objects", "A fresh read of the file on disk: slide 1 has the chart under the picture; slide 2 has the pasted picture.", async (s) => {
      const { pic, chart } = await pictureAndChart();
      const ord = await order(0);
      s.check(under(ord, chart.id, pic.id), "slide 1: the chart is below the picture");
      s.check((await shapesOf(1, "picture")).length === slide2Pictures + 1, "slide 2: the pasted picture is there");
      s.check(sameBytes(await fileBytes(abs), current), "the file on disk is the last written one");
    });

    await h.step("pz-7", "⌘Z after each write restores the original bytes", "⌘Z once per write (picture, chart, to front, back a layer, Sắp xếp, paste = 6): the last one makes the file byte-identical to the original.", async (s) => {
      let presses = 0;
      while (!sameBytes(current, original) && presses < 10) {
        await key("z", { meta: true });
        presses++;
        current = await written(abs, current, 6, `⌘Z ${presses}`);
        await verify(s, `⌘Z ${presses}`);
        await sleep(100);
      }
      s.check(presses === 6, `six writes took six ⌘Z (${presses})`);
      s.check(sameBytes(current, original), `the file is byte-identical to the original (${current.length} vs ${original.length} bytes)`);
    });

    await h.step("pz-8", "qa_office_check passes after each write", "After every write above the Office verifier passes on the file on disk.", async (s) => {
      s.must(verified > 0, `the verifier ran ${verified} times`);
      s.check(!verdicts.length, verdicts.length ? `verifier problems: ${verdicts.join(" | ")}` : "the verifier passed after every write");
    });
  },
};

export default scenario;
