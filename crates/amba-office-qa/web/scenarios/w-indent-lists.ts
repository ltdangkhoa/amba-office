/**
 * Paragraph indents and numbering kinds in the Word page view, on the synthetic
 * `edit-docx`: the paragraph dialog (spacing menu) sets a 1.27 cm first-line indent and a hanging
 * indent; the numbering picker applies each of its five kinds (1., 1.1., a), i), I.), reusing a
 * kind's definition the second time; Tab moves a legal item to level 1 (1.1.); ⌘Z undoes the
 * level and the kind byte for byte. Checked in `word/document.xml` and `word/numbering.xml` on
 * disk, the Office verifier after each write and the labels painted from the file's layout.
 */
import { byTestId, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { pickControl } from "../grid";
import type { Harness, StepContext } from "../harness";
import { clickText, fileShows, paraIndex, pPrAttr, wordIdle, wordKey, wordReady, wordView, type BodyPara } from "../word";
import { labelBox } from "../wordLabels";
import type { Scenario } from "../scenario";

const FILE = "desk/Thut le.docx";
const P1 = "Đoạn một của bài kiểm tra.";
const P2 = "Đoạn hai nối vào đây.";
const P3 = "Đoạn ba có chữ đậm.";
const W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const KINDS: Array<[kind: string, label: string, lvlText: string]> = [
  ["decimal", "1.", "%1."],
  ["legal", "1.", "%1.%2."],
  ["letterParen", "a)", "%1)"],
  ["romanParen", "i)", "%1)"],
  ["upperRoman", "I.", "%1."],
];

const find = (ps: BodyPara[], text: string) => ps.find((p) => p.text.startsWith(text));
const ind = (p: BodyPara | undefined, attr: string) => (p ? pPrAttr(p.el, "ind", attr) : null);
/** The paragraph's list level (`w:numPr/w:ilvl/@w:val`), null outside a list. */
const ilvl = (p: BodyPara | undefined) => p?.el.getElementsByTagNameNS(W, "ilvl")[0]?.getAttributeNS(W, "val") ?? null;
/** The label painted before the third paragraph ("" when none). */
const label3 = () => labelBox(paraIndex(P3))?.text ?? "";
/** Waits until the bar reads the caret's paragraph as numbered (Tab then moves the level). */
const numbered = () => waitFor(() => byTestId("fb-numbering", wordView().el)?.getAttribute("aria-pressed") === "true", "numbering on in the bar", 8000);
const abstracts = async (abs: string) => ((await zipPart(abs, "word/numbering.xml")) ?? "").split("<w:abstractNum ").length - 1;

async function verified(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

/** x (points) where `text` starts on page 1, 0 when it is not painted. */
function textX(text: string): number {
  for (const l of wordView().textOf(0)?.lines ?? []) {
    const at = l.chars.map((c) => c.ch).join("").indexOf(text.slice(0, 8));
    if (at >= 0) return l.chars[at]?.x0 ?? 0;
  }
  return 0;
}

function setField(el: HTMLElement, value: string, event: "input" | "change") {
  (el as HTMLInputElement).value = value;
  el.dispatchEvent(new Event(event, { bubbles: true }));
}

/** Opens the paragraph dialog at the caret, fills it and applies it. */
async function indentDialog(fields: { left?: string; special: "none" | "firstLine" | "hanging"; by?: string }) {
  await pickControl("spacing", "indent:dialog");
  const dlg = await testId("word-para-dialog", document, 5000);
  if (fields.left !== undefined) setField(await testId("word-para-left", dlg), fields.left, "input");
  setField(await testId("word-para-special", dlg), fields.special, "change");
  await sleep(50);
  if (fields.by !== undefined) setField(await testId("word-para-by", dlg), fields.by, "input");
  await sleep(50);
  (await testId("word-para-apply", dlg)).click();
  await waitFor(() => !document.querySelector('[data-testid="word-para-dialog"]'), "the dialog closed", 8000);
}

async function settled() {
  await wordIdle();
  await waitFor(() => !wordView().el.querySelector('svg[data-patch="true"]'), "the layout painted", 10_000).catch(() => null);
}

const scenario: Scenario = {
  ref: "w-indent-lists",
  title: "Word paragraph indents and numbering kinds",
  async run(h: Harness) {
    let abs = "";
    let beforeLegal = new Uint8Array();
    const opened = await h.step("wil-1", "First-line indent 1.27 cm", "The paragraph dialog sets a 1.27 cm first-line indent: w:ind firstLine 720 twips on disk, and the line is drawn 36 pt further in.", async (s) => {
      const p = await projectWith(h, "Word Indent QA", [["edit-docx", FILE]]);
      abs = p.abs(FILE);
      await openFromTree(FILE);
      await wordReady();
      const x0 = textX(P1);
      await clickText(paraIndex(P1), 2);
      await indentDialog({ special: "firstLine", by: "1.27" });
      const { paras } = await fileShows(abs, (ps) => ind(find(ps, P1), "firstLine") === "720", "the first-line indent written");
      s.check(ind(find(paras, P1), "hanging") === null, "no hanging indent beside it");
      await settled();
      const x1 = await waitFor(() => (textX(P1) > x0 + 30 ? textX(P1) : null), "the line drawn further in", 8000).catch(() => textX(P1));
      s.check(Math.abs(x1 - x0 - 36) < 1, `the first line moved 36 pt in (${x0.toFixed(1)} to ${x1.toFixed(1)} pt)`);
      await verified(s, abs);
      await s.shot();
    });
    if (!opened) {
      for (const [id, short] of [["wil-2", "Hanging indent"], ["wil-3", "Each list kind"], ["wil-4", "Change level"], ["wil-5", "Undo"]]) h.skip(id, short, "", "skipped: step wil-1 failed");
      return;
    }

    await h.step("wil-2", "Hanging indent", "Left 1.27 cm with a 1.27 cm hanging indent writes w:left 720 and w:hanging 720 without w:firstLine.", async (s) => {
      await clickText(paraIndex(P2), 2);
      await indentDialog({ left: "1.27", special: "hanging", by: "1.27" });
      const { paras } = await fileShows(abs, (ps) => ind(find(ps, P2), "hanging") === "720", "the hanging indent written");
      const p = find(paras, P2);
      s.check(ind(p, "left") === "720" && ind(p, "firstLine") === null, `w:ind left ${ind(p, "left")}, firstLine ${ind(p, "firstLine")}`);
      await verified(s, abs);
    });

    await h.step("wil-3", "Each list kind", "The numbering picker applies each kind to the paragraph; its label is painted and numbering.xml holds the kind. Applying a kind again reuses its definition.", async (s) => {
      await clickText(paraIndex(P3), 2);
      for (const [kind, label, lvlText] of KINDS) {
        await pickControl("numberKind", kind);
        await settled();
        const got = await waitFor(() => (label3() === label ? label : null), `label ${label}`, 10_000).catch(() => label3());
        s.check(got === label, `${kind}: label ${got} (want ${label})`);
        const num = (await zipPart(abs, "word/numbering.xml")) ?? "";
        s.check(num.includes(`w:lvlText w:val="${lvlText}"`), `${kind}: numbering.xml holds lvlText ${lvlText}`);
      }
      const before = await abstracts(abs);
      beforeLegal = await fileBytes(abs);
      await pickControl("numberKind", "legal");
      await settled();
      await waitFor(() => (label3() === "1." ? true : null), "the legal label again", 10_000).catch(() => null);
      s.check((await abstracts(abs)) === before, `legal again reuses its definition (${before} definitions)`);
      await verified(s, abs);
      await s.shot();
    });

    let beforeTab = new Uint8Array();
    await h.step("wil-4", "Change level", "Tab at the start of the legal item moves it to level 1: ilvl 1 on disk and the label 1.1. painted.", async (s) => {
      beforeTab = await fileBytes(abs);
      await clickText(paraIndex(P3), 0);
      await numbered();
      await wordKey("Tab");
      const { paras } = await fileShows(abs, (ps) => ilvl(find(ps, P3)) === "1", "the level written");
      s.check(ilvl(find(paras, P3)) === "1", "the item is at level 1");
      await settled();
      const got = await waitFor(() => (label3() === "1.1." ? "1.1." : null), "label 1.1.", 10_000).catch(() => label3());
      s.check(got === "1.1.", `label ${got} (want 1.1.)`);
      await verified(s, abs);
    });

    await h.step("wil-5", "Undo", "⌘Z undoes the level and then the legal kind, each giving the file back byte for byte.", async (s) => {
      await wordKey("z", { meta: true });
      await settled();
      const back = await waitFor(async () => (sameBytes(await fileBytes(abs), beforeTab) ? true : null), "the level undone", 12_000).catch(() => false);
      s.check(back, "undo of the level gives the file back, byte for byte");
      await wordKey("z", { meta: true });
      await settled();
      const kindBack = await waitFor(async () => (sameBytes(await fileBytes(abs), beforeLegal) ? true : null), "the kind undone", 12_000).catch(() => false);
      s.check(kindBack, "undo of the kind gives the file back, byte for byte");
      const got = await waitFor(() => (label3() === "I." ? "I." : null), "label I. again", 10_000).catch(() => label3());
      s.check(got === "I.", `the label before the last kind is back (${got})`);
      await verified(s, abs);
      await s.shot();
    });
  },
};

export default scenario;
