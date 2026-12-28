/**
 * Empty placeholders and new text boxes on a slide, on the synthetic
 * deck `deck-empty-ph-pptx`: one 16:9 slide whose title placeholder has no `p:txBody` and whose
 * content placeholder is missing from the slide (the layout has it).
 *
 * Every step is a person's: the prompts ("Bấm để thêm tiêu đề", "Bấm để thêm nội dung") show in
 * the view; a click on one puts it in typing mode, the first text writes the file
 * (`ppt/slides/slide1.xml`: a `p:txBody` for the title, a new `p:sp` with the layout's `p:ph`
 * for the content), a right-click on the slide adds a text box (`txBox="1"`) at that point,
 * the Office verifier (`qa_office_check`) passes after every write, the prompts are in neither
 * the exported PDF nor the thumbnail strip, and ⌘Z takes every write back until the file is
 * byte-identical to the original.
 */
import { click, frames, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes, squash, zipPart, officeVerify } from "../files";
import type { Harness, StepContext } from "../harness";
import { host, hostCan } from "../host";
import { inView, isOn, stripShows, texts, viewer } from "../slides";
import type { Scenario } from "../scenario";

const FILE = "desk/Deck.pptx";
const SLIDE_PART = "ppt/slides/slide1.xml";
const EMU = 12700;

interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}
interface Ph {
  shape: string | null;
  role: string;
  idx: number;
  rect: Rect;
}
interface Layout {
  width: number;
  height: number;
  slides: Array<{ placeholders: Ph[]; shapes: Array<{ id: string; rect: Rect }> }>;
  texts: Array<{ slide: number; shape: string; shapePara: number | null; text: string; rect: Rect }>;
}

/** The `p:sp` blocks of a slide part. */
const shapes = (xml: string) => Array.from(xml.matchAll(/<p:sp>.*?<\/p:sp>/gs)).map((m) => m[0]);
const idOf = (sp: string) => /<p:cNvPr id="(\d+)"/.exec(sp)?.[1] ?? "";

const scenario: Scenario = {
  ref: "p3-placeholders",
  title: "Empty placeholders and new text boxes on a slide",
  async run(h: Harness) {
    let abs = "";
    let pid = "";
    let original: Uint8Array = new Uint8Array();
    let current: Uint8Array = new Uint8Array();
    let writes = 0;
    let titleId = "";
    const verdicts: string[] = [];
    let verified = 0;

    const layout = () => hostCan("slideLayout")({ projectId: pid, path: FILE }, "vi") as Promise<Layout>;
    const placeholders = async () => (await layout()).slides[0].placeholders;
    const textarea = () => viewer()?.querySelector<HTMLTextAreaElement>('[data-testid="slide-typing-input"]') ?? null;
    const prompts = () => Array.from(viewer()?.querySelectorAll<HTMLElement>('[data-testid="slide-ph-prompt"]') ?? []);
    const xml = async () => (await zipPart(abs, SLIDE_PART)) ?? "";
    const main = () => viewer()!.querySelector<HTMLElement>('[data-testid="slides-main"]')!;

    /** Client px of a slide point. */
    async function client(x: number, y: number): Promise<{ x: number; y: number }> {
      const r = main().getBoundingClientRect();
      const s = r.width / (await layout()).width;
      return { x: r.left + x * s, y: r.top + y * s };
    }
    const centre = (r: Rect) => ({ x: r.x + r.w / 2, y: r.y + Math.min(r.h / 2, 30) });

    function pointer(type: string, x: number, y: number, target: Element) {
      const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") ? 1 : 0, pointerId: 1, pointerType: "mouse", isPrimary: true };
      target.dispatchEvent(new (type.startsWith("pointer") ? PointerEvent : MouseEvent)(type, init));
    }
    async function clickAt(x: number, y: number) {
      await sleep(600);
      pointer("pointerdown", x, y, main());
      pointer("mousedown", x, y, main());
      pointer("pointerup", x, y, window as unknown as Element);
      pointer("mouseup", x, y, main());
      pointer("click", x, y, main());
      await frames(3);
    }
    async function doubleClick(x: number, y: number) {
      await sleep(600);
      for (let i = 0; i < 2; i++) {
        pointer("pointerdown", x, y, main());
        pointer("mousedown", x, y, main());
        pointer("pointerup", x, y, window as unknown as Element);
        pointer("mouseup", x, y, main());
        pointer("click", x, y, main());
        await sleep(40);
      }
      pointer("dblclick", x, y, main());
      await frames(2);
    }
    /** What the textarea reports as the user types `value` (one input event). */
    function typed(el: HTMLTextAreaElement, value: string) {
      el.value = value;
      el.setSelectionRange(value.length, value.length);
      el.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: value.slice(-1) }));
    }
    async function written(before: Uint8Array, what: string): Promise<Uint8Array> {
      const now = await waitFor(async () => {
        const b = await fileBytes(abs);
        return sameBytes(b, before) ? null : b;
      }, `${what} written to the file`, 15_000);
      writes++;
      await sleep(500);
      return now;
    }
    async function verify(s: StepContext, after: string) {
      const v = await officeVerify(abs);
      verified++;
      if (v.problems.length) verdicts.push(`${after}: ${v.problems.join("; ")}`);
      s.check(!v.problems.length, `qa_office_check passes after ${after}${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    }
    const ids = (x: string) => Array.from(x.matchAll(/<p:cNvPr id="(\d+)"/g)).map((m) => m[1]);

    const ok = await h.step("p3ph-1", "The prompts show in the empty placeholders", "Open the deck: the empty title shows \"Bấm để thêm tiêu đề\" and the content placeholder the slide lacks shows \"Bấm để thêm nội dung\", faint, over the slide; the file has no text in it.", async (s) => {
      const p = await projectWith(h, "Slide placeholders QA", [["deck-empty-ph-pptx", FILE]]);
      abs = p.abs(FILE);
      pid = p.project.id;
      await openFromTree(FILE);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(1, 20_000);
      original = await fileBytes(abs);
      current = original;
      const phs = await placeholders();
      s.check(phs.length === 2, `the layout lists 2 empty placeholders (${phs.map((x) => `${x.role}:${x.shape ?? "none"}`).join(", ")})`);
      const title = phs.find((x) => x.role === "title");
      s.check(!!title?.shape, "the title placeholder is a shape of the slide");
      s.check(phs.some((x) => x.role === "body" && x.shape === null), "the content placeholder is one the slide has no shape for");
      titleId = title?.shape ?? "";
      await waitFor(() => prompts().length === 2, "both prompts on screen", 8000);
      const shown = prompts().map((p) => (p.textContent ?? "").trim());
      s.check(texts("slides_ph_title").includes(shown[0]) || texts("slides_ph_title").includes(shown[1]), `the title prompt reads one of ${texts("slides_ph_title").join(" | ")} (${shown.join(" | ")})`);
      s.check(shown.some((t) => texts("slides_ph_body").includes(t)), "the content prompt shows");
      const x = await xml();
      s.check(!/<a:t>/.test(x), "slide1.xml has no text");
      s.check(!shapes(x).some((sp) => idOf(sp) === titleId && sp.includes("<p:txBody")), "the title shape has no p:txBody");
      await s.shot();
    });
    if (!ok) {
      for (const [id, short] of [["p3ph-2", "Not in PDF"], ["p3ph-3", "Type a title"], ["p3ph-4", "Clear it"], ["p3ph-5", "Missing body"], ["p3ph-6", "Text box"], ["p3ph-7", "Undo"]]) h.skip(id, short, "", "skipped: step p3ph-1 failed");
      return;
    }

    await h.step("p3ph-2", "The prompts are in neither the PDF nor the thumbnails", "Export the slide to PDF with the prompts showing: the PDF has none of the prompt text; the thumbnail strip has none either.", async (s) => {
      const button = await testId("slides-export-pdf", viewer()!, 10_000);
      const pdf = FILE.replace(/\.pptx$/, ".pdf");
      await host().willSave(pdf);
      click(button);
      await hostCan("pdfSaved")(pdf, 30_000);
      const info = await hostCan("pdfInfo")(await fileBytes(abs.replace(/\.pptx$/, ".pdf")));
      const all = squash(info.text.join(" "));
      const words = ["Bấm để thêm", "Click to add", "tiêu đề", "nội dung"].map(squash);
      s.check(info.pages === 1, `the PDF has 1 page (${info.pages})`);
      s.check(!words.some((w) => all.includes(w)), `no prompt text in the PDF (text: "${all.slice(0, 80)}")`);
      const strip = inView("slides-thumbs");
      s.check(!!strip && !words.some((w) => squash(strip.textContent ?? "").includes(w)), "no prompt text in the thumbnail strip");
      s.check(prompts().length === 2, "the prompts still show in the view");
    });

    await h.step("p3ph-3", "Click the title prompt and type a title", "Click the title prompt and type \"Tiêu đề QA\": the file gets a p:txBody for that title shape (empty a:bodyPr, a:lstStyle, then the text), the prompt goes away, and the layout reads the title back.", async (s) => {
      const phs = await placeholders();
      const t = phs.find((x) => x.role === "title")!;
      const c = await client(centre(t.rect).x, centre(t.rect).y);
      await clickAt(c.x, c.y);
      const el = await waitFor(() => textarea(), "the typing textarea", 5000);
      s.check(document.activeElement === el && el.value === "", "typing starts with an empty paragraph and the keyboard in it");
      s.check(!prompts().some((p) => p.dataset.phRole === "title"), "the title prompt is hidden while typing");
      s.check(!/<p:txBody/.test(shapes(await xml()).find((sp) => idOf(sp) === titleId) ?? ""), "nothing is written before the first key");
      typed(el, "Tiêu đề QA");
      current = await written(current, "the title");
      const sp = shapes(await xml()).find((x) => idOf(x) === titleId) ?? "";
      s.check(/<p:txBody>\s*<a:bodyPr\s*\/>\s*<a:lstStyle\s*\/>\s*<a:p>/.test(sp), "the shape got <p:txBody> with an empty a:bodyPr and a:lstStyle, then a:p");
      s.check(sp.includes("<a:t>Tiêu đề QA</a:t>"), "the text is in the shape");
      press("Escape", {}, textarea() ?? document.body);
      await sleep(600);
      const l = await layout();
      s.check(l.texts.some((x) => x.shape === titleId && x.text === "Tiêu đề QA" && x.shapePara === 0), "the layout reads the title back");
      await waitFor(() => !prompts().some((p) => p.dataset.phRole === "title"), "the title prompt gone", 5000);
      await verify(s, "the title");
      await s.shot();
    });

    await h.step("p3ph-4", "Clearing the title leaves the placeholder", "Double-click the title, select all and delete: the shape stays in the file with an empty paragraph (it is not deleted) and the prompt comes back.", async (s) => {
      const l = await layout();
      const line = l.texts.find((x) => x.shape === titleId)!;
      const c = await client(line.rect.x + Math.min(line.rect.w / 4, 40), line.rect.y + line.rect.h / 2);
      await doubleClick(c.x, c.y);
      const el = await waitFor(() => textarea(), "the title in edit mode", 5000);
      typed(el, "");
      current = await written(current, "the cleared title");
      const sp = shapes(await xml()).find((x) => idOf(x) === titleId) ?? "";
      s.check(sp !== "", "the title shape is still in the file");
      s.check(!/<a:t>[^<]/.test(sp), "its text is gone");
      press("Escape", {}, textarea() ?? document.body);
      await waitFor(() => prompts().some((p) => p.dataset.phRole === "title"), "the title prompt back", 8000);
      s.check((await placeholders()).some((x) => x.shape === titleId), "the layout lists the placeholder again");
      await verify(s, "clearing the title");
    });

    await h.step("p3ph-5", "Type in the content placeholder the slide lacks", "Click the \"Bấm để thêm nội dung\" prompt and type \"Nội dung QA\": the file gets a new p:sp with the layout's p:ph, an empty p:spPr (frame inherited) and a new unique shape id, in one write with the text.", async (s) => {
      const before = ids(await xml());
      const body = (await placeholders()).find((x) => x.role === "body")!;
      const c = await client(centre(body.rect).x, centre(body.rect).y);
      await clickAt(c.x, c.y);
      const el = await waitFor(() => textarea(), "the typing textarea", 5000);
      typed(el, "Nội dung QA");
      current = await written(current, "the content");
      const x = await xml();
      const sp = shapes(x).find((b) => b.includes("Nội dung QA")) ?? "";
      s.check(sp.includes("<p:ph"), "the new shape is a placeholder (p:ph from the layout)");
      s.check(/<p:spPr\s*\/>|<p:spPr><\/p:spPr>/.test(sp), "its p:spPr is empty (the frame is inherited)");
      const all = ids(x);
      s.check(new Set(all).size === all.length && !before.includes(idOf(sp)), `its id ${idOf(sp)} is new and every id is unique (${all.join(",")})`);
      s.check(!/<a:t>[^<]*Nội dung QA[^<]*<\/a:t>/.test(shapes(x).filter((b) => b !== sp).join("")), "the text is in that one shape only");
      await sleep(600);
      const l = await layout();
      s.check(l.texts.some((t) => t.text === "Nội dung QA" && t.shapePara === 0), "the layout reads the content back");
      const r = l.texts.find((t) => t.text === "Nội dung QA")!.rect;
      s.check(r.y > l.height / 4, `the text sits in the layout's content frame (y=${Math.round(r.y)})`);
      await waitFor(() => !prompts().some((p) => p.dataset.phRole === "body"), "the content prompt gone", 5000);
      s.check(isOn("fb-bold"), "the format commands are enabled in the new shape");
      press("Escape", {}, textarea() ?? document.body);
      await sleep(500);
      await verify(s, "the content placeholder");
      await s.shot();
    });

    await h.step("p3ph-6", "Add a text box from the slide menu and type in it", "Right-click an empty spot of the slide and choose \"Thêm hộp chữ\": a text box starts there; type \"Hộp chữ QA\": the file has a p:sp with txBox=\"1\" at that point, then select it: the move, resize and rotate box fits it.", async (s) => {
      const l = await layout();
      const at = { x: 120, y: l.height - 90 };
      const c = await client(at.x, at.y);
      main().dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: c.x, clientY: c.y, button: 2, buttons: 2 }));
      const item = await waitFor(() => document.querySelector<HTMLElement>('[data-item-id="slide-add-textbox"]'), "the \"Thêm hộp chữ\" menu item", 5000);
      s.check(texts("slides_menu_add_textbox").includes((item.textContent ?? "").trim()), `the item reads "${(item.textContent ?? "").trim()}"`);
      click(item);
      const el = await waitFor(() => textarea(), "the typing textarea", 5000);
      typed(el, "Hộp chữ QA");
      current = await written(current, "the text box");
      const x = await xml();
      const sp = shapes(x).find((b) => b.includes("txBox=\"1\"")) ?? "";
      s.check(sp.includes("<a:t>Hộp chữ QA</a:t>"), "the text box holds the text");
      const off = /<a:off x="(\d+)" y="(\d+)"\/>/.exec(sp);
      const [ox, oy] = [Number(off?.[1]) / EMU, Number(off?.[2]) / EMU];
      s.check(Math.abs(ox - at.x) <= 1 && Math.abs(oy - at.y) <= 1, `it sits at the clicked point (${Math.round(ox)}, ${Math.round(oy)} pt for ${at.x}, ${Math.round(at.y)})`);
      const all = ids(x);
      s.check(new Set(all).size === all.length, `shape ids are unique (${all.join(",")})`);
      s.check(isOn("fb-bold"), "the format commands are enabled while typing in the text box");
      press("Escape", {}, textarea() ?? document.body);
      await sleep(600);
      await verify(s, "the text box");
      // Select it by a click: the existing transform box works on the new shape.
      const l2 = await layout();
      const line = l2.texts.find((t) => t.text === "Hộp chữ QA")!;
      const frame = l2.slides[0].shapes.find((x) => x.id === line.shape)!.rect;
      const p = await client(frame.x + frame.w - 20, frame.y + frame.h / 2);
      await clickAt(p.x, p.y);
      await waitFor(() => inView("slide-xfrm-box"), "the transform box over the text box", 5000);
      const box = inView("slide-xfrm-box")!.getBoundingClientRect();
      const m = main().getBoundingClientRect();
      const sc = m.width / l2.width;
      s.check(Math.abs(box.left - (m.left + frame.x * sc)) < 3 && Math.abs(box.width - frame.w * sc) < 3, "the transform box (move, resize, rotate handles) fits the new text box");
      s.check(!!inView("slide-xfrm-handle-se") || !!inView("slide-xfrm-rotate"), "its resize and rotate handles show");
      await s.shot();
    });

    await h.step("p3ph-7", "⌘Z takes every write back", "⌘Z once per write: the text box, the content shape with its text, the cleared title and the typed title each go in one step, and the file is byte-identical to the original.", async (s) => {
      const root = viewer()!;
      const expected = writes;
      let presses = 0;
      while (!sameBytes(current, original) && presses < 12) {
        root.focus({ preventScroll: true });
        press("z", { meta: true }, root);
        presses++;
        current = await written(current, `⌘Z ${presses}`);
        writes--;
        await verify(s, `⌘Z ${presses}`);
      }
      s.check(sameBytes(current, original), `after ${presses} × ⌘Z the file is byte-identical to the original`);
      s.check(presses === expected, `one ⌘Z per write: ${presses} presses for ${expected} writes (a shape and its first text are one step)`);
      await waitFor(() => prompts().length === 2, "both prompts back", 8000);
      s.must(verified > 0, `the verifier ran ${verified} times`);
      s.check(!verdicts.length, verdicts.length ? `verifier problems: ${verdicts.join(" | ")}` : "the verifier passed after every write");
    });
  },
};

export default scenario;
