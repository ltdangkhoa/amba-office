/**
 * Built-in styles on use and "Chèn mục lục", on the synthetic `styles-docx` (a report
 * whose styles.xml has Normal only, three pages): Heading 1, Heading 2 and Caption are picked
 * from the style menu and each adds Word's definition in the same write; the heading navigator
 * lists the new headings; "Chèn mục lục" puts a `TOC \o "1-3" \h \z \u` field with entries,
 * pages and `_Toc` links at the caret; a third heading is added and "Cập nhật mục lục" lists it.
 * ⌘Z after every write gives the file back byte for byte (⌘⇧Z writes it again).
 */
import { byTestId, click, frames, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { bar, control, pickControl, pressControl } from "../grid";
import type { Harness, StepContext } from "../harness";
import { clickText, documentXml, paraIndex, paraText, wordIdle, wordKey, wordReady, wordView } from "../word";
import { reveal } from "../wordHunt";
import type { Scenario } from "../scenario";

const FILE = "desk/Bao cao.docx";
const W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

const styles = async (abs: string) => (await zipPart(abs, "word/styles.xml")) ?? "";
const count = (xml: string, re: RegExp) => (xml.match(re) ?? []).length;

async function verified(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

async function written(abs: string, before: Uint8Array, what: string) {
  await waitFor(async () => !sameBytes(await fileBytes(abs), before), what, 10_000);
  await wordIdle();
}

/** The caret at the start of the paragraph starting `start`. */
async function caretAt(start: string) {
  const i = paraIndex(start);
  await reveal(i);
  await clickText(i, 0);
}

/** `pStyle` of the body paragraph starting `start` in `xml`. */
function styleOf(xml: string, start: string): string | null {
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  for (const p of Array.from(doc.getElementsByTagNameNS(W, "p"))) {
    const text = Array.from(p.getElementsByTagNameNS(W, "t")).map((t) => t.textContent ?? "").join("");
    if (text.startsWith(start)) return p.getElementsByTagNameNS(W, "pStyle")[0]?.getAttribute("w:val") ?? null;
  }
  return null;
}

/** The outline tab's headings, as `level:text`, level from the layout. */
async function navigator(): Promise<string[]> {
  if (!byTestId("word-pages-sidebar")) click(await testId("word-pages-sidebar-toggle", document, 5000));
  click(await testId("word-pages-tab-outline", document, 5000));
  await frames(3);
  return Array.from(document.querySelectorAll('[data-testid="word-pages-heading"]')).map((e) => (e.getAttribute("title") ?? "").trim());
}

/** The TOC entries of `xml`: text before the tab and the page after it. */
function tocEntries(xml: string): string[] {
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  return Array.from(doc.getElementsByTagNameNS(W, "hyperlink")).map((h) => {
    const ts = Array.from(h.getElementsByTagNameNS(W, "t")).map((t) => t.textContent ?? "");
    return `${ts[0]}\t${ts[1]}`;
  });
}

/** What the layout says: `text\tpage label` of the headings, in order. */
function layoutEntries(): string[] {
  const l = wordView().layout.value;
  return (l?.headings ?? []).map((h) => `${h.text}\t${l?.pages[h.page]?.label ?? "?"}`);
}

/** ⌘Z gives `before` back byte for byte; ⌘⇧Z writes the same edit again. */
async function undoRedo(s: StepContext, abs: string, before: Uint8Array, after: Uint8Array) {
  await wordKey("z", { meta: true });
  await written(abs, after, "⌘Z written").catch(() => s.note("⌘Z wrote nothing"));
  const back = await fileBytes(abs);
  s.check(sameBytes(back, before), `⌘Z gives the file back byte for byte (${back.length} vs ${before.length} bytes)`);
  await wordKey("z", { meta: true, shift: true });
  await written(abs, before, "⌘⇧Z written").catch(() => s.note("⌘⇧Z wrote nothing"));
  const again = await fileBytes(abs);
  s.check(again.length === after.length, `⌘⇧Z writes the edit again (${again.length} vs ${after.length} bytes)`);
}

const scenario: Scenario = {
  ref: "w-styles-toc",
  title: "Word built-in styles on use and insert table of contents",
  async run(h: Harness) {
    let abs = "";
    const opened = await h.step("wst-1", "A file without heading styles", "styles.xml has no Heading or Caption style; the style menu offers Heading 1, Heading 2 and Caption anyway; the bar has Chèn mục lục.", async (s) => {
      const p = await projectWith(h, "Word styles QA", [["styles-docx", FILE]]);
      abs = p.abs(FILE);
      await openFromTree(FILE);
      await wordReady();
      const x = await styles(abs);
      s.check(!/styleId="(Heading\d|Caption|TOC\d)"/.test(x), "styles.xml has no heading, caption or contents style");
      s.check(!!(await control("insertToc").catch(() => null)), "the Chèn mục lục button is in the format bar");
      await caretAt("Tổng quan");
      await wordIdle();
      click(await control("style"));
      await frames(2);
      for (const id of ["Heading1", "Heading2", "Caption"]) s.check(!!byTestId(`fb-style-${id}`, bar()), `the style menu offers ${id}`);
      click(await control("style"));
      await frames(2);
      await s.shot();
    });
    if (!opened) {
      for (const [id, short] of [["wst-2", "Heading 1 added on use"], ["wst-3", "Heading 2 added on use"], ["wst-4", "Caption added on use"], ["wst-5", "Insert a table of contents"], ["wst-6", "Add a heading, update the contents"]]) h.skip(id, short, "", "skipped: step wst-1 failed");
      return;
    }

    for (const [id, short, start, style, level] of [
      ["wst-2", "Heading 1 added on use", "Tổng quan", "Heading1", 0],
      ["wst-3", "Heading 2 added on use", "Chi tiết theo khu vực", "Heading2", 1],
    ] as const) {
      await h.step(id, short, `${style} on "${start}" adds Word's definition once (name, basedOn, next, uiPriority, qFormat, outline level ${level}) with the paragraph's style in one write; the navigator lists it; ⌘Z and ⌘⇧Z.`, async (s) => {
        const before = await fileBytes(abs);
        await caretAt(start);
        await pickControl("style", style);
        await written(abs, before, `${style} written`);
        const after = await fileBytes(abs);
        const x = await styles(abs);
        s.check(count(x, new RegExp(`w:styleId="${style}"`, "g")) === 1, `${style} is in styles.xml once`);
        const def = x.slice(x.indexOf(`w:styleId="${style}"`));
        s.check(/<w:basedOn w:val="Normal"\/>/.test(def) && /<w:next w:val="Normal"\/>/.test(def) && /<w:qFormat\/>/.test(def) && /<w:uiPriority w:val="9"\/>/.test(def), "basedOn Normal, next Normal, qFormat and uiPriority 9 are set");
        s.check(new RegExp(`<w:outlineLvl w:val="${level}"/>`).test(def), `the outline level is ${level}`);
        s.check(styleOf(await documentXml(abs), start) === style, `"${start}" has the style ${style}`);
        const nav = await navigator();
        s.check(nav.includes(start), `the heading navigator lists "${start}" (${nav.join(" | ")})`);
        await verified(s, abs);
        await undoRedo(s, abs, before, after);
        await s.shot();
      });
    }

    await h.step("wst-4", "Caption added on use", "Caption on the figure line adds the Caption style in the same write; Caption is in the style menu; ⌘Z and ⌘⇧Z.", async (s) => {
      const before = await fileBytes(abs);
      await caretAt("Hình 1.");
      await pickControl("style", "Caption");
      await written(abs, before, "Caption written");
      const after = await fileBytes(abs);
      s.check(count(await styles(abs), /w:styleId="Caption"/g) === 1, "Caption is in styles.xml once");
      s.check(styleOf(await documentXml(abs), "Hình 1.") === "Caption", "the figure line has the style Caption");
      await verified(s, abs);
      await undoRedo(s, abs, before, after);
      await s.shot();
    });

    await h.step("wst-5", "Insert a table of contents", "Chèn mục lục at the start of the report writes the TOC \\o \"1-3\" \\h \\z \\u field: entries and pages as the layout has them, links to _Toc bookmarks on the headings, TOC 1-2 styles added; one write; ⌘Z and ⌘⇧Z.", async (s) => {
      const before = await fileBytes(abs);
      await caretAt("Báo cáo kết quả");
      await pressControl("insertToc");
      await written(abs, before, "the table of contents written");
      const after = await fileBytes(abs);
      const xml = await documentXml(abs);
      s.check(/<w:instrText[^>]*> TOC \\o "1-3" \\h \\z \\u <\/w:instrText>/.test(xml), "the TOC field code is written");
      s.check(["begin", "separate", "end"].every((k) => xml.includes(`w:fldCharType="${k}"`)), "the field has begin, separate and end");
      const entries = tocEntries(xml);
      const expected = layoutEntries();
      s.check(JSON.stringify(entries) === JSON.stringify(expected), `entries ${JSON.stringify(entries)} match the headings and pages ${JSON.stringify(expected)}`);
      s.check(entries.length === 2 && !entries.some((e) => e.endsWith("\t?")), "two entries with page numbers");
      const anchors = Array.from(xml.matchAll(/w:anchor="(_Toc\d+)"/g)).map((m) => m[1]);
      s.check(anchors.length === 2 && anchors.every((a) => xml.includes(`w:name="${a}"`)), `each entry links to a _Toc bookmark on its heading (${anchors.join(", ")})`);
      const x = await styles(abs);
      s.check(/w:styleId="TOC1"/.test(x) && /w:styleId="TOC2"/.test(x) && /w:styleId="TOC3"/.test(x), "TOC 1-3 styles are added");
      s.check(!!(await control("updateToc").catch(() => null)), "the bar now offers Cập nhật mục lục");
      await verified(s, abs);
      await undoRedo(s, abs, before, after);
      await s.shot();
    });

    await h.step("wst-6", "Add a heading, update the contents", "Heading 1 on \"Kết luận\", then Cập nhật mục lục lists it with its page; ⌘Z takes the update back.", async (s) => {
      const i = paraIndex("Kết luận");
      s.check(paraText(i).startsWith("Kết luận"), "Kết luận is in the layout");
      const b1 = await fileBytes(abs);
      await caretAt("Kết luận");
      await pickControl("style", "Heading1");
      await written(abs, b1, "Heading 1 written");
      const b2 = await fileBytes(abs);
      s.check(!tocEntries(await documentXml(abs)).some((e) => e.startsWith("Kết luận")), "the stored contents do not list Kết luận yet");
      await pressControl("updateToc");
      await written(abs, b2, "the table of contents updated");
      const b3 = await fileBytes(abs);
      const entries = tocEntries(await documentXml(abs));
      const expected = layoutEntries();
      s.check(JSON.stringify(entries) === JSON.stringify(expected), `entries ${JSON.stringify(entries)} match the headings and pages ${JSON.stringify(expected)}`);
      s.check(entries.length === 3 && entries[2]?.startsWith("Kết luận\t"), "Kết luận is the third entry");
      await verified(s, abs);
      await undoRedo(s, abs, b2, b3);
      await s.shot();
    });
  },
};

export default scenario;
