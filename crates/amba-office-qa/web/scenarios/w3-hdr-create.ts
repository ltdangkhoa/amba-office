/**
 * Creating a header and a footer in a Word file that has none (the synthetic `edit-docx`), then
 * a bullet and a picture inside them: a double click in the empty top margin of a page creates
 * `word/header1.xml` (part, relationship, content type and the section's default reference) and
 * puts the caret in it, typing reaches it; the bar's bullets button numbers its paragraph; the
 * image picker puts a picture in the header with the relationship in the header part's own rels;
 * the bar's "Thêm đầu trang / chân trang" menu adds a footer. Checked in the parts on disk, the
 * Office verifier after each write, the painted page, and the file reopened from the tree.
 */
import { byTestId, frames, sleep, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, zipNames, zipPart } from "../files";
import { pickControl, pressControl } from "../grid";
import type { Harness, StepContext } from "../harness";
import { hostCan } from "../host";
import { bodyParas, clickText, documentXml, paraIndex, paraText, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const FILE = "desk/Dau trang moi.docx";
const PNG = "desk/wide.png";
const P1 = "Đoạn một của bài kiểm tra";
const HEAD = "Đầu trang mới";
const FOOT = "Chân trang mới";
const W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

async function verified(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

async function part(abs: string, name: string): Promise<string> {
  const x = await zipPart(abs, name);
  if (x === null) throw new Error(`${name} missing`);
  return x;
}

/** The text of a part's paragraphs, joined by `|` (NFC). */
async function partText(abs: string, name: string): Promise<string> {
  const doc = new DOMParser().parseFromString(await part(abs, name), "application/xml");
  return Array.from(doc.getElementsByTagNameNS(W, "p"))
    .map((p) => Array.from(p.getElementsByTagNameNS(W, "t")).map((t) => t.textContent ?? "").join("").normalize("NFC"))
    .join("|");
}

const inMode = () => wordView().stories.hfMode.value;
const dimmed = () => !!byTestId("word-hf-dim", wordView().el);
const exists = async (abs: string, name: string) => (await zipNames(abs)).includes(name);

/** A double click at page point (x, y) of page 1. */
async function dblclickAt(x: number, y: number): Promise<void> {
  await sleep(550);
  const v = wordView();
  const page = v.el.querySelector<HTMLElement>('.wpv-page[data-page="0"]')!;
  const r = page.getBoundingClientRect();
  const k = v.scale.value;
  page.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true, composed: true, button: 0, clientX: r.left + x * k, clientY: r.top + y * k }));
  await frames(2);
  await sleep(200);
}

interface Pic {
  rect: { x: number; y: number; w: number; h: number };
}
const pics = () => (wordView() as unknown as { image: { picturesOf: (page: number) => Pic[] } }).image.picturesOf(0);

const scenario: Scenario = {
  ref: "w3-hdr-create",
  title: "Word headers and footers: create, type, bullet, picture",
  async run(h: Harness) {
    let abs = "";
    let bodyBefore: string[] = [];
    const opened = await h.step("w3hc-1", "A double click in the top margin creates the header", "The file has no header. A double click in the empty top margin of page 1 writes word/header1.xml, its relationship, its content type and the section's default header reference, enters header/footer mode with the caret inside, and typed text goes into the new part.", async (s) => {
      const p = await projectWith(h, "Word Header Create QA", [["edit-docx", FILE], ["pic-png-wide", PNG]]);
      abs = p.abs(FILE);
      await openFromTree(FILE);
      await wordReady();
      s.check(!(await exists(abs, "word/header1.xml")), "the fixture has no header part");
      bodyBefore = bodyParas(await documentXml(abs)).map((x) => x.text);
      await dblclickAt(300, 20);
      await waitFor(() => exists(abs, "word/header1.xml"), "word/header1.xml written", 15_000);
      await wordIdle();
      s.check(/Target="header1\.xml"/.test(await part(abs, "word/_rels/document.xml.rels")), "the main part relates to header1.xml");
      s.check(/PartName="\/word\/header1\.xml"[^>]*wordprocessingml\.header\+xml/.test(await part(abs, "[Content_Types].xml")), "[Content_Types].xml has the header override");
      s.check(/<w:headerReference w:type="default" r:id="[^"]+"\/>/.test(await documentXml(abs)), "the section's sectPr has the default header reference");
      s.check(JSON.stringify(bodyParas(await documentXml(abs)).map((x) => x.text)) === JSON.stringify(bodyBefore), "the body text is unchanged");
      await verified(s, abs);
      await waitFor(() => inMode() && dimmed(), "header/footer mode entered", 10_000);
      s.check(inMode() && dimmed(), "the body is dimmed and the new header is being edited");
      await typeText(HEAD);
      await wordIdle();
      await waitFor(async () => (await partText(abs, "word/header1.xml")).includes(HEAD), "the typed header written", 12_000);
      s.check((await partText(abs, "word/header1.xml")) === HEAD, `header1.xml reads "${HEAD}"`);
      await verified(s, abs);
      await s.shot();
    });
    if (!opened) {
      for (const [id, short] of [["w3hc-2", "A bullet in the header"], ["w3hc-3", "A picture in the header"], ["w3hc-4", "The menu adds a footer; reopen"]]) h.skip(id, short, "", "skipped: step w3hc-1 failed");
      return;
    }

    await h.step("w3hc-2", "A bullet in the header", "With the caret in the header paragraph the bar's Bullets button numbers it (numPr in header1.xml, a list definition in the file) and the page draws the marker.", async (s) => {
      await pressControl("bullets");
      await wordIdle();
      await waitFor(async () => (await part(abs, "word/header1.xml")).includes("<w:numPr>"), "the bullet written to the header", 12_000);
      const header = await part(abs, "word/header1.xml");
      s.check(/<w:numPr><w:ilvl w:val="0"\/><w:numId w:val="\d+"\/><\/w:numPr>/.test(header), "the header paragraph has numPr at level 0");
      s.check(await exists(abs, "word/numbering.xml"), "the file has a numbering part for the list");
      s.check((await partText(abs, "word/header1.xml")) === HEAD, "the header text is kept");
      s.check(!/<w:numPr>/.test(await documentXml(abs)), "the body has no list");
      await verified(s, abs);
      await s.shot();
    });

    await h.step("w3hc-3", "A picture in the header", "With the caret at the end of the header text, Chèn ảnh and the PNG: the picture goes into header1.xml, its image relationship into word/_rels/header1.xml.rels (not into the main part's), and the page draws it in the header area.", async (s) => {
      const mainRels = await part(abs, "word/_rels/document.xml.rels");
      await clickText(paraIndex(HEAD), Array.from(HEAD).length);
      await hostCan("pickPicture")(PNG, () => pressControl("insertImage"));
      await waitFor(async () => (await part(abs, "word/header1.xml")).includes("<w:drawing"), "the picture written to the header", 15_000);
      await wordIdle();
      s.check(await exists(abs, "word/media/image1.png"), "word/media/image1.png is in the package");
      const rels = (await zipPart(abs, "word/_rels/header1.xml.rels")) ?? "";
      s.check(/Target="media\/image1\.png"/.test(rels) && /relationships\/image"/.test(rels), "word/_rels/header1.xml.rels relates the header to the picture");
      s.check((await part(abs, "word/_rels/document.xml.rels")) === mainRels, "the main part's relationships are untouched");
      s.check(!(await documentXml(abs)).includes("<w:drawing"), "the body has no picture");
      s.check(/r:embed="rId\d+"/.test(await part(abs, "word/header1.xml")), "the header's picture points at its own relationship");
      const shown = await waitFor(() => pics()[0], "the picture painted on the page", 10_000);
      s.check(shown.rect.y < 72, `the picture is drawn in the header area (y ${Math.round(shown.rect.y)} pt)`);
      await verified(s, abs);
      await s.shot();
    });

    await h.step("w3hc-4", "The menu adds a footer; reopen", "Esc leaves the mode; the bar's \"Thêm đầu trang / chân trang\" menu adds a footer (footer1.xml with its relationship, content type and reference) and the caret goes into it; after the file is closed and opened again from the tree the page draws the header text and the footer text.", async (s) => {
      await wordKey("Escape");
      s.check(!inMode(), "Esc leaves header/footer mode");
      await pickControl("headerFooter", "footer");
      await waitFor(() => exists(abs, "word/footer1.xml"), "word/footer1.xml written", 15_000);
      await wordIdle();
      s.check(/Target="footer1\.xml"/.test(await part(abs, "word/_rels/document.xml.rels")), "the main part relates to footer1.xml");
      s.check(/PartName="\/word\/footer1\.xml"[^>]*wordprocessingml\.footer\+xml/.test(await part(abs, "[Content_Types].xml")), "[Content_Types].xml has the footer override");
      s.check(/<w:footerReference w:type="default"/.test(await documentXml(abs)), "the section's sectPr has the default footer reference");
      s.check((await partText(abs, "word/header1.xml")).startsWith(HEAD), "the header keeps its text");
      await waitFor(() => inMode(), "header/footer mode entered for the footer", 10_000);
      await typeText(FOOT);
      await wordIdle();
      await waitFor(async () => (await partText(abs, "word/footer1.xml")).includes(FOOT), "the typed footer written", 12_000);
      s.check((await partText(abs, "word/footer1.xml")) === FOOT, `footer1.xml reads "${FOOT}"`);
      await verified(s, abs);
      await wordKey("Escape");
      // Away to the image and back: the viewer lays the saved file out again.
      await openFromTree(PNG);
      await sleep(600);
      await openFromTree(FILE);
      await wordReady();
      await waitFor(() => paraText(paraIndex(HEAD)) === HEAD, "the reopened layout with the header", 15_000);
      await waitFor(() => paraText(paraIndex(FOOT)) === FOOT, "the reopened layout with the footer", 15_000);
      s.check(paraText(paraIndex(P1)).startsWith(P1), "the body still starts with its first paragraph");
      s.check((await fileBytes(abs)).length > 0, "the file is saved");
      await s.shot();
    });
  },
};

export default scenario;
