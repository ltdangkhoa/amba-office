/**
 * Whole tasks in the Word page view on synthetic documents (`hunt-*-docx`), one
 * recorded row per action (`wordHunt.ts`): optimistic vs relaid caret, Word's
 * result on the file's text, the notice shown, the Office verifier. Journeys: a công văn from
 * an empty document, editing a hợp đồng, paste, IME (Telex) typing, an undo/redo storm, a long
 * document and selections. Run with `--verify-layout`. Failing rows are bugs to triage; the
 * ones that reproduce are kept as single steps in `w-hunt-bugs`.
 */
import { frames, sleep, waitFor } from "../dom";
import { openFromTree, projectWith, sameBytes } from "../files";
import { pickControl, pressControl } from "../grid";
import type { Harness } from "../harness";
import { clickText, documentXml, paraIndex, paraText, typeText, wordKey, wordReady, wordView } from "../word";
import { all, bold, type Expect, reveal, breakBefore, bytesOf, centred, dblclickText, dragText, has, imeCompose, imeRewrite, Journey, lacks, level, parasOf, pasteClip, seq, settled, type Row } from "../wordHunt";
import type { Scenario } from "../scenario";

const FILES: Array<[string, string]> = [
  ["hunt-blank-docx", "desk/Cong van.docx"],
  ["hunt-contract-docx", "desk/Hop dong.docx"],
  ["hunt-contract-docx", "desk/Dan.docx"],
  ["hunt-blank-docx", "desk/Go tieng Viet.docx"],
  ["hunt-contract-docx", "desk/Hoan tac.docx"],
  ["hunt-long-docx", "desk/Tai lieu dai.docx"],
  ["hunt-contract-docx", "desk/Chon.docx"],
  ["hunt-contract-docx", "desk/Go danh sach.docx"],
];

const key = (k: string, m: { meta?: boolean; shift?: boolean; alt?: boolean } = {}) => wordKey(k, m);
const len = (t: string) => Array.from(t.normalize("NFC")).length;
const at = async (start: string, off: number) => {
  const i = paraIndex(start);
  await reveal(i);
  await clickText(i, off);
};
/** Click at the end of the paragraph starting `start` (its whole text). */
const endOf = async (start: string) => {
  const i = paraIndex(start);
  await reveal(i);
  await clickText(i, len(paraText(i)));
};
const rep = async (k: string, n: number, m: { meta?: boolean; shift?: boolean } = {}) => {
  for (let i = 0; i < n; i++) await key(k, m);
};

const TITLE = "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM";
const MOTTO = "Độc lập - Tự do - Hạnh phúc";

async function congVan(j: Journey) {
  await clickText(0, 0);
  await j.act("wh1-1", "Type the national title in an empty document", () => typeText(TITLE), { expect: has(TITLE) });
  await j.act("wh1-2", "Centre the title (format bar)", () => pickControl("align", "center"), { expect: centred(TITLE), noCaret: true });
  await j.act("wh1-3", "Shift+Home selects the title, ⌘B", async () => {
    await key("Home", { shift: true });
    await key("b", { meta: true });
  }, { expect: bold(TITLE), noCaret: true });
  await endOf(TITLE);
  await j.act("wh1-4", "Enter after the centred title, type the motto", async () => {
    await key("Enter");
    await typeText(MOTTO);
  }, { expect: all(seq(TITLE, MOTTO), centred(MOTTO)) });
  await j.act("wh1-5", "Enter, type the number line, align it left", async () => {
    await key("Enter");
    await typeText("Số: 15/CV-ABC");
    await pickControl("align", "left");
    // Waits: like wh1-2, the caret follows a format-bar alignment once the file has it; the
    // caret read right after the click is the typed (still centred) one.
  }, { expect: seq(TITLE, MOTTO, "Số: 15/CV-ABC"), noCaret: true });
  await endOf("Số: 15/CV-ABC");
  await j.act("wh1-6", "Enter, type a clause, turn on numbering", async (mark) => {
    await key("Enter");
    await typeText("Căn cứ Luât Doanh nghiệp năm 2020");
    mark();
    await pressControl("numbering");
  }, { waits: "command", expect: level("Căn cứ Luât", 0) });
  await endOf("Căn cứ Luât");
  await j.act("wh1-7", "Enter in the numbered item, type the next clause", async () => {
    await key("Enter");
    await typeText("Căn cứ Điều lê công ty");
  }, { expect: all(level("Căn cứ Điều", 0), seq("Căn cứ Luât Doanh nghiệp năm 2020", "Căn cứ Điều lê công ty")) });
  await j.act("wh1-8", "Enter, Tab on the empty item, type a nested item", async () => {
    await key("Enter");
    await key("Tab");
    await typeText("Quy chế tài chính");
  }, { expect: level("Quy chế tài chính", 1) });
  await j.act("wh1-9", "Enter, type a second nested item", async () => {
    await key("Enter");
    await typeText("Quy chế nhân sự");
  }, { expect: all(level("Quy chế nhân sự", 1), seq("Quy chế tài chính", "Quy chế nhân sự")) });
  await j.act("wh1-10", "Enter twice on the empty nested item, then once more (leave the list)", async (mark) => {
    await key("Enter");
    await settled();
    await key("Enter");
    await settled();
    mark();
    await key("Enter");
  }, { waits: "enter", expect: (ps) => (ps.includes("Quy chế nhân sự") ? null : "nested item lost") });
  await j.act("wh1-11", "Type “Nơi nhận:”, Tab, “Giám đốc” outside the list", async () => {
    await typeText("Nơi nhận:");
    await key("Tab");
    await typeText("Giám đốc");
  }, { expect: all(has("Nơi nhận:\tGiám đốc"), level("Nơi nhận:", null)) });
  await j.act("wh1-12", "Enter, “- Như trên;”, Tab, “(đã ký)”", async () => {
    await key("Enter");
    await typeText("- Như trên;");
    await key("Tab");
    await typeText("(đã ký)");
  }, { expect: seq("Nơi nhận:\tGiám đốc", "- Như trên;\t(đã ký)") });
  await j.act("wh1-13", "Page break (format bar), type the appendix title", async () => {
    await pressControl("pageBreak");
    await settled();
    await typeText("PHỤ LỤC");
  }, { expect: all(has("PHỤ LỤC"), breakBefore("PHỤ LỤC")) });
  await at("Căn cứ Luât", 9);
  await j.act("wh1-14", "Fix a typo in the middle: Delete “â”, type “ậ”", async () => {
    await key("Delete");
    await typeText("ậ");
  }, { expect: all(has("Căn cứ Luật Doanh nghiệp năm 2020"), level("Căn cứ Luật", 0)) });
  await at("Căn cứ Điều lê", 13);
  await j.act("wh1-15", "Fix a typo with Shift+→ over “ê” and typing “ệ”", async () => {
    await key("ArrowRight", { shift: true });
    await typeText("ệ");
  }, { expect: has("Căn cứ Điều lệ công ty") });
  await at(MOTTO, 0);
  await j.act("wh1-16", "Backspace at the start of the motto joins it to the title", () => key("Backspace"), { expect: has(TITLE + MOTTO) });
  await j.act("wh1-17", "Enter splits them again", () => key("Enter"), { waits: "enter", expect: all(seq(TITLE, MOTTO), centred(MOTTO)) });
}

const C = {
  ledger: "Lập sổ sách và báo cáo thuế theo quy định.",
  advise: "Tư vấn chế độ kế toán khi Bên A yêu cầu.",
  term: "Thời hạn thực hiện là mười hai tháng kể từ ngày ký.",
  total: "Tổng giá trị là 120.000.000 đồng, chưa gồm thuế.",
  pay: "Thanh toán theo bảng dưới đây.",
  scope: "Phạm vi công việc",
  general: "Hai bên cam kết thực hiện đúng các điều khoản.",
};

async function hopDong(j: Journey) {
  await at(C.ledger, 7);
  await j.act("wh2-1", "Rewrite a level-3 clause: Shift+End, type over", async () => {
    await key("End", { shift: true });
    await typeText("chứng từ và sổ sách kế toán.");
  }, { expect: all(has("Lập sổ chứng từ và sổ sách kế toán."), level("Lập sổ chứng từ", 2)) });
  await endOf("Lập sổ chứng từ");
  await j.act("wh2-2", "Enter at the end of a level-3 item, type a new item", async () => {
    await key("Enter");
    await typeText("Đối chiếu số liệu ngân hàng.");
  }, { expect: all(seq("Lập sổ chứng từ và sổ sách kế toán.", "Đối chiếu số liệu ngân hàng."), level("Đối chiếu", 2)) });
  await at("Đối chiếu", 0);
  await j.act("wh2-3", "Backspace at the new item's start takes its number off", () => key("Backspace"), { waits: "command", expect: all(has("Đối chiếu số liệu ngân hàng."), level("Đối chiếu", null)) });
  await j.act("wh2-4", "Backspace again joins it to the item above", () => key("Backspace"), { expect: has("Lập sổ chứng từ và sổ sách kế toán.Đối chiếu số liệu ngân hàng.") });
  await at(C.term, 0);
  await j.act("wh2-5", "Tab at a level-2 item's start (→ level 3)", () => key("Tab"), { waits: "tab", expect: level(C.term, 2) });
  await j.act("wh2-6", "Shift+Tab back (→ level 2)", () => key("Tab", { shift: true }), { waits: "tab", expect: level(C.term, 1) });
  await j.act("wh2-7", "Shift+Tab again (→ level 1)", () => key("Tab", { shift: true }), { waits: "tab", expect: level(C.term, 0) });
  await j.act("wh2-8", "Tab (→ level 2 again)", () => key("Tab"), { waits: "tab", expect: level(C.term, 1) });
  await at(C.total, 0);
  await j.act("wh2-9", "Enter at an item's start leaves an empty item above", () => key("Enter"), { waits: "enter", expect: all(seq("", C.total), level(C.total, 1)) });
  await j.act("wh2-10", "Backspace removes the empty item's number, Backspace joins up", async () => {
    await key("ArrowUp");
    await settled();
    await key("Backspace");
    await settled();
    await key("Backspace");
  }, { expect: all(seq("Giá trị hợp đồng", C.total), level(C.total, 1)) });
  await at(C.term, 10);
  await j.act("wh2-11", "Rewrite inside a clause: double-click a word and type", async () => {
    await dblclickText(paraIndex(C.term), 10);
    await typeText("triển khai ");
  }, { expect: has("Thời hạn triển khai hiện là mười hai tháng kể từ ngày ký.") });
  await endOf("Tạm ứng khi ký");
  await j.act("wh2-12", "Type in a horizontally merged table cell", () => typeText(" (30%)"), { expect: has("Tạm ứng khi ký (30%)") });
  await endOf("Đợt 2 và 3");
  await j.act("wh2-13", "Type in a vertically merged table cell", () => typeText(" cuối"), { expect: has("Đợt 2 và 3 cuối") });
  await j.act("wh2-14", "Insert a row below in the merged-cell row", () => pickControl("table", "rowBelow"), {
    noCaret: true,
    expect: (_, xml) => ((xml.match(/<w:tr[ >]/g) ?? []).length === 5 ? null : `table has ${(xml.match(/<w:tr[ >]/g) ?? []).length} rows (Word 5)`),
  });
  await endOf("36.000.000");
  await j.act("wh2-15", "Enter in a table cell adds a paragraph in the cell", async () => {
    await key("Enter");
    await typeText("đồng");
  }, { expect: seq("36.000.000", "đồng") });
  await endOf(C.general);
  await j.act("wh2-16", "Enter at the last item, Enter on the empty item ends the list", async () => {
    await key("Enter");
    await settled();
    await key("Enter");
    await typeText("Đại diện các bên");
  }, { expect: level("Đại diện các bên", null) });
}

const RANGE_HTML = '<meta charset="utf-8"><table><tr><td>Hàng</td><td>Số</td></tr><tr><td>Cam</td><td>12</td></tr></table>';
const RANGE_TSV = "Hàng\tSố\nCam\t12";
const HOM = "Hôm nay, các bên gồm Bên A và Bên B thỏa thuận như sau.";

async function paste(j: Journey) {
  await endOf(HOM);
  await j.act("wh3-1", "Paste plain text with a tab into a paragraph", () => pasteClip(" Địa điểm:\tHà Nội"), { expect: has(`${HOM} Địa điểm:\tHà Nội`) });
  await j.act("wh3-2", "Paste plain text with two lines into a paragraph", () => pasteClip("\nDòng một\nDòng hai"), { waits: "command", expect: seq(`${HOM} Địa điểm:\tHà Nội`, "Dòng một", "Dòng hai") });
  await endOf(C.scope);
  await j.act("wh3-3", "Paste rich text (one bold paragraph from a web page) into a list item", () => pasteClip(" và bảo mật", '<meta charset="utf-8"><p><b> và bảo mật</b></p>'), {
    expect: all(has(`${C.scope} và bảo mật`), level(C.scope, 0)),
  });
  await endOf(C.general);
  await j.act("wh3-4", "Paste rich text with two paragraphs into a list item", () => pasteClip("Đoạn web một\nĐoạn web hai", '<meta charset="utf-8"><p>Đoạn web một</p><p>Đoạn <i>web</i> hai</p>'), {
    waits: "command",
    expect: seq(`${C.general}Đoạn web một`, "Đoạn web hai"),
  });
  await at(C.pay, 10);
  await j.act("wh3-5", "Paste an Excel range in the middle of a list item", () => pasteClip(RANGE_TSV, RANGE_HTML), {
    waits: "command",
    expect: all(has("Cam", "12"), (ps) => (ps.some((p) => p.startsWith("Thanh toán")) && ps.some((p) => p.endsWith("dưới đây.")) ? null : "the item's text lost")),
  });
  await endOf("48.000.000");
  await j.act("wh3-6", "Paste plain text with a tab into a table cell", () => pasteClip(" đ\tVND"), { expect: (ps) => (ps.some((p) => p.startsWith("48.000.000")) ? null : "cell text lost") });
  await endOf("Đợt 1");
  await j.act("wh3-7", "Paste an Excel range into a table cell", () => pasteClip(RANGE_TSV, RANGE_HTML), { waits: "command", expect: has("Hàng", "Cam") });
  await endOf("Hợp đồng lập thành");
  await j.act("wh3-8", "Paste plain text with a trailing newline into a paragraph", () => pasteClip(" Ký tên.\n"), { expect: has("Hợp đồng lập thành hai bản có giá trị như nhau. Ký tên.") });
}

async function ime(j: Journey) {
  await clickText(0, 0);
  await j.act("wh4-1", "Type “Xin chào ” then Telex “vieejt” (marked text) at the paragraph end", async () => {
    await typeText("Xin chào ");
    await imeCompose(["v", "vi", "vie", "viê", "việ", "việt"]);
  }, { expect: has("Xin chào việt") });
  await at("Xin chào", 0);
  await j.act("wh4-2", "Telex “tooi” + space at the paragraph start", async () => {
    await imeCompose(["t", "to", "tô", "tôi"]);
    await typeText(" ");
  }, { expect: has("tôi Xin chào việt") });
  await at("tôi Xin", 8);
  await j.act("wh4-3", "Telex “dd” in the middle of a word", () => imeCompose(["d", "đ"]), { expect: has("tôi Xin đchào việt") });
  await endOf("tôi Xin");
  await j.act("wh4-4", "Backspace-style Telex (Backspace rewrites) “ddeemf” at the end", async () => {
    await typeText(" ");
    await imeRewrite(["d", 1, "đ", "e", 1, "ê", "m", 2, "ềm"]);
  }, { expect: has("tôi Xin đchào việt đềm") });
  await j.act("wh4-5", "Enter, “Nơi nhận:”, Tab, Telex “giams” after the tab", async () => {
    await key("Enter");
    await typeText("Nơi nhận:");
    await key("Tab");
    await imeCompose(["g", "gi", "gia", "giam", "giám"]);
  }, { expect: has("Nơi nhận:\tgiám") });
  await j.act("wh4-6", "A composition cancelled (empty commit) inserts nothing", () => imeCompose(["d", "đ"], ""), { expect: has("Nơi nhận:\tgiám") });
  await j.act("wh4-7", "Backspace-style rewrite at a paragraph start: “aa” → “â”", async () => {
    await key("Enter");
    await imeRewrite(["a", 1, "â", "n"]);
  }, { expect: has("ân") });
  await j.act("wh4-8", "⌘Z after IME typing", () => key("z", { meta: true }), { waits: "undo", expect: lacks("ân") });
}

async function imeList(contract: Journey) {
  await endOf(C.scope);
  await contract.act("wh4-9", "Telex “mowis” at the end of a list item", async () => {
    await typeText(" ");
    await imeCompose(["m", "mo", "mơ", "mơi", "mới"]);
  }, { expect: all(has(`${C.scope} mới`), level(C.scope, 0)) });
  await at(C.advise, 0);
  await contract.act("wh4-10", "Telex at a list item's start", async () => {
    await imeCompose(["c", "ca", "cá", "các"]);
    await typeText(" ");
  }, { expect: all(has(`các ${C.advise}`), level("các Tư vấn", 2)) });
}

async function undoStorm(j: Journey, h: Harness) {
  const original = await bytesOf(j.abs);
  const edits: Array<[string, () => Promise<void>, Expect?]> = [
    ["click + type", async () => (await endOf(C.scope), await typeText(" chính"))],
    ["Enter + type", async () => (await key("Enter"), await typeText("Mục mới"))],
    ["Backspace ×3", () => rep("Backspace", 3)],
    ["Tab at item start", async () => (await at(C.term, 0), await key("Tab"))],
    ["Shift+Tab", () => key("Tab", { shift: true })],
    ["type mid-word", async () => (await at(C.ledger, 4), await typeText("XYZ"))],
    ["Delete ×2", () => rep("Delete", 2)],
    ["select word + ⌘B", async () => (await dblclickText(paraIndex("Tư vấn"), 2), await key("b", { meta: true }))],
    ["page break", async () => (await at(C.total, 5), await pressControl("pageBreak")), breakBefore("giá trị là 120")],
    ["type in a cell", async () => (await endOf("40%"), await typeText(" năm"))],
    ["row below", () => pickControl("table", "rowBelow")],
    ["paste one line", async () => (await endOf(HOM), await pasteClip(" (bản sao)"))],
    ["Enter at item start", async () => (await at(C.general, 0), await key("Enter"))],
    ["select across + Delete", async () => (await dragText([paraIndex(C.advise), 4], [paraIndex("Thời hạn"), 4]), await key("Delete"))],
    ["type after delete", () => typeText("QQ")],
    ["centre", () => pickControl("align", "center"), centred("Tư vQQ")],
    ["numbering off", async () => (await at("Giá trị", 0), await pressControl("numbering")), level("Giá trị", null)],
    ["Enter ×2", async () => (await endOf("Giá trị"), await rep("Enter", 2))],
    ["type", () => typeText("Cuối")],
    ["Backspace join", async () => (await at("Cuối", 0), await key("Backspace"))],
    ["⌘A-free select Shift+→×5 + type", async () => (await at(HOM, 0), await rep("ArrowRight", 5, { shift: true }), await typeText("Ngày"))],
    ["type end", async () => (await endOf("Hợp đồng lập"), await typeText(" Hết."))],
  ];
  let n = 0;
  for (const [what, fn, expect] of edits) {
    n++;
    await j.act(`wh5-e${n}`, `Edit ${n}: ${what}`, fn, { noCaret: true, expect });
  }
  const afterXml = await documentXml(j.abs);
  const depth = wordView().editor.undoStack.value.length;
  await h.step("wh5-depth", "Undo storm: every edit is one undo step", `After ${edits.length} edits the undo stack holds one step per edit.`, async (s) => {
    s.check(depth === edits.length, `undo stack ${depth} for ${edits.length} edits (${wordView().editor.undoStack.value.map((x) => x.kind).join(",")})`);
  });
  await h.step("wh5-fast", "Five ⌘Z pressed fast undo five steps", "⌘Z five times without waiting between presses: five steps are undone, as in Word.", async (s) => {
    const before = wordView().editor.undoStack.value.length;
    for (let i = 0; i < 5; i++) {
      await key("z", { meta: true });
      await frames(1);
    }
    await settled();
    await sleep(500);
    await settled();
    const after = wordView().editor.undoStack.value.length;
    s.check(before - after === 5, `${before - after} of 5 fast ⌘Z undone`);
    await s.shot();
  });
  await h.step("wh5-back", "⌘Z all the way back gives the original bytes", "⌘Z (waiting for each) until nothing is left to undo: the file is byte for byte the original.", async (s) => {
    for (let i = 0; i < 60 && wordView().editor.undoStack.value.length; i++) {
      await key("z", { meta: true });
      await settled();
    }
    s.check(!wordView().editor.undoStack.value.length, `undo stack empty (${wordView().editor.undoStack.value.length} left)`);
    const now = await bytesOf(j.abs);
    if (!sameBytes(now, original)) {
      const xml = await documentXml(j.abs);
      s.note(`file now: ${JSON.stringify(parasOf(xml)).slice(0, 1200)}`);
    }
    s.check(sameBytes(now, original), "bytes equal the original");
    await s.shot();
  });
  await h.step("wh5-fwd", "⌘⇧Z all the way forward gives the edited text", "⌘⇧Z until nothing is left to redo: the file's text equals the text after the 22 edits.", async (s) => {
    for (let i = 0; i < 60 && wordView().editor.redoStack.value.length; i++) {
      await key("z", { meta: true, shift: true });
      await settled();
    }
    s.check(!wordView().editor.redoStack.value.length, `redo stack empty (${wordView().editor.redoStack.value.length} left)`);
    const want = parasOf(afterXml);
    const got = parasOf(await documentXml(j.abs));
    const diff = want.map((w, i) => (w === got[i] ? "" : `${i}: ${JSON.stringify(got[i])} ≠ ${JSON.stringify(w)}`)).filter(Boolean);
    s.check(!diff.length && want.length === got.length, `text after redo matches (${diff.slice(0, 4).join("; ")}${want.length !== got.length ? ` count ${got.length}/${want.length}` : ""})`);
    await s.shot();
  });
}

/** Index of the last paragraph that starts on `page`. */
function lastParaOn(page: number): number {
  const f = wordView().fragmentsOf(page);
  return Math.max(...f.map((g) => g.paragraph));
}

async function longDoc(j: Journey) {
  const p60 = "Đoạn 060";
  await at(p60, 8);
  await j.act("wh6-1", "Type on page 3+", () => typeText(" (sửa)"), { expect: (ps) => (ps.some((p) => p.startsWith("Đoạn 060 (sửa) Nội dung")) ? null : "edit not in Đoạn 060") });
  const p3 = wordView().tops.value[2] ?? 0;
  const body = wordView().el.querySelector<HTMLElement>('[data-testid="word-pages-body"]');
  if (body) body.scrollTop = p3;
  await waitFor(() => wordView().fragmentsOf(2).length, "page 3 painted", 10_000);
  const i = lastParaOn(2);
  const text = paraText(i);
  await clickText(i, 0);
  await j.act("wh6-2", "Enter at the start of page 3's last paragraph pushes it down", () => key("Enter"), { waits: "enter", expect: seq("", text) });
  await j.act("wh6-3", "Backspace pulls it back", () => key("Backspace"), { expect: (ps) => (ps.filter((p) => p === "").length === 0 && ps.includes(text) ? null : "empty paragraph left or text lost") });
  await clickText(i, 0);
  await j.act("wh6-4", "Enter ×6 at a page bottom, then Backspace ×6", async () => {
    await rep("Enter", 6);
    await settled();
    await rep("Backspace", 6);
  }, { expect: (ps) => (ps.filter((p) => p === "").length === 0 ? null : `${ps.filter((p) => p === "").length} empty paragraphs left`) });
  await j.act("wh6-5", "Scroll to page 6 and keep typing (goes in at the caret)", async () => {
    const body = wordView().el.querySelector<HTMLElement>('[data-testid="word-pages-body"]');
    if (body) body.scrollTop = wordView().tops.value[5] ?? body.scrollHeight;
    await frames(3);
    await sleep(300);
    await typeText("K");
  }, { expect: (ps) => (ps.some((p) => p === `K${text}`) ? null : "K not at the caret") });
  const last = "Đoạn 120";
  await endOf(last);
  await j.act("wh6-6", "Type at the very end of the document", () => typeText(" Hết."), { expect: (ps) => (ps.some((p) => p.startsWith(last) && p.endsWith("Hết.")) ? null : "not at the end") });
  await j.act("wh6-7", "Enter ×3 and type at the end", async () => {
    await rep("Enter", 3);
    await typeText("Ký tên");
  }, { expect: seq("", "", "Ký tên") });
}

async function selection(j: Journey) {
  await at(HOM, 0);
  await j.act("wh7-1", "Shift+→ ×8 then type replaces “Hôm nay,”", async () => {
    await rep("ArrowRight", 8, { shift: true });
    await typeText("Ngày ký,");
  }, { expect: has("Ngày ký, các bên gồm Bên A và Bên B thỏa thuận như sau.") });
  const bt = "Bên B cung cấp dịch vụ kế toán hằng tháng cho Bên A.";
  await j.act("wh7-2", "Double-click “Bên”, type “Công ty ”", async () => {
    await dblclickText(paraIndex(bt), 1);
    await typeText("Công ty ");
  }, { expect: has("Công ty B cung cấp dịch vụ kế toán hằng tháng cho Bên A.") });
  await j.act("wh7-3", "Drag from one item into the next, type", async () => {
    await dragText([paraIndex(C.advise), 7], [paraIndex(C.term), 9]);
    await typeText("X");
  }, { expect: all(has("Tư vấn Xthực hiện là mười hai tháng kể từ ngày ký."), lacks(C.term)) });
  await at("Công ty B", 0);
  await j.act("wh7-4", "Shift+↓ ×2 then Delete", async () => {
    await rep("ArrowDown", 2, { shift: true });
    await key("Delete");
  }, { expect: lacks("Công ty B cung cấp") });
  await j.act("wh7-5", "Shift+← ×3 from the caret, type", async () => {
    await rep("ArrowLeft", 3, { shift: true });
    await typeText("Z");
  }, { noCaret: false });
  await at(C.total, 4);
  await j.act("wh7-6", "Shift+End then Shift+Home (selection flips), type", async () => {
    await key("End", { shift: true });
    await key("Home", { shift: true });
    await typeText("Giá: ");
  }, { expect: has("Giá:  giá trị là 120.000.000 đồng, chưa gồm thuế.") });
  await j.act("wh7-7", "⌘A then type replaces the whole document", async () => {
    await key("a", { meta: true });
    await typeText("Mới");
  }, { expect: (ps) => (ps.filter((p) => p).join("|") === "Mới" ? null : `document holds ${JSON.stringify(ps.filter((p) => p)).slice(0, 200)}`) });
  await j.act("wh7-8", "⌘Z restores the document", () => key("z", { meta: true }), { waits: "undo", expect: has(C.pay) });
  await j.act("wh7-9", "⌘A then Delete empties the document", async () => {
    await key("a", { meta: true });
    await key("Delete");
  }, { expect: (ps) => (ps.every((p) => !p) ? null : `left ${JSON.stringify(ps.filter((p) => p)).slice(0, 200)}`) });
}

const scenario: Scenario = {
  ref: "w-hunt",
  title: "Word whole tasks (bug hunt)",
  async run(h: Harness) {
    h.stepDeadlineMs = 90_000;
    const rows: Row[] = [];
    let abs: (r: string) => string = (r) => r;
    const ok = await h.step("wh-0", "Open the hunt project", "Seven synthetic documents in one project; the empty one opens laid out.", async () => {
      abs = (await projectWith(h, "Word Hunt", FILES)).abs;
      await openFromTree(FILES[0][1]);
      await wordReady();
    });
    if (!ok) return;
    const journey = async (name: string, file: string, run: (j: Journey) => Promise<void>) => {
      const opened = await h.step(`open-${name}`, `Open ${file}`, `${file} opens laid out.`, async () => {
        await openFromTree(file);
        await wordReady();
        await waitFor(() => wordView().el.querySelector(".wpv-page"), "a page", 10_000);
      });
      if (opened) await run(new Journey(h, rows, name, abs(file))).catch((e) => h.skip(`${name}-abort`, `${name} stopped`, "", String(e)));
    };
    await journey("công văn", FILES[0][1], congVan);
    await journey("hợp đồng", FILES[1][1], hopDong);
    await journey("paste", FILES[2][1], paste);
    await journey("ime", FILES[3][1], ime);
    await journey("ime-list", FILES[7][1], imeList);
    await journey("undo", FILES[4][1], (j) => undoStorm(j, h));
    await journey("long", FILES[5][1], longDoc);
    await journey("selection", FILES[6][1], selection);
    h.metrics = { red: rows.filter((r) => r.red.length).length, total: rows.length, rows: rows.filter((r) => r.red.length) };
  },
};

export default scenario;
