/**
 * Password-protected legacy Office files against the real app: a workbook encrypted with
 * RC4 CryptoAPI (`xls-crypto`, the `xls-values` book) asks for its password in the preview; a
 * wrong password says so, the right one opens the canvas grid. An edit saves back encrypted
 * under the same password (the host still refuses a wrong password for the saved file) and
 * reopening shows the edit. A workbook under Excel's default password (`xls-velvet`) opens with
 * no prompt; an encrypted .doc and .ppt open as pages and slides after the password. A
 * slide moved in the encrypted .ppt saves back encrypted under the same password, reopens with
 * the new order, and one ⌘Z restores the original encrypted bytes.
 * The password is the fixtures' test value.
 */
import { click, press, sleep, waitFor } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes } from "../files";
import { displayed, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host, hostCan, type QaDocument } from "../host";
import { pickThumb, stripKey, stripShows, thumbs, viewer, written } from "../slides";
import { wordReady, wordView } from "../word";
import { isCompoundFile, onTop, openXls, typeCell } from "../xls";
import type { Scenario } from "../scenario";

const CRYPTO = "desk/Bang luong.xls";
const VELVET = "desk/Mac dinh.xls";
const DOC = "desk/Bao cao mat.doc";
const PPT = "desk/Trinh chieu mat.ppt";
/** Test value of the QA fixtures (never a real secret). */
const PASSWORD = "amba-qa-1";
const SHEET = "Số liệu";

const prompt = () => onTop("[data-testid='office-password-prompt']")[0] ?? null;
const waitPrompt = () => waitFor(prompt, "the password prompt", 20_000);
const either = (key: "office_password_wrong" | "office_password_title") => host().texts(key);

/** Types `password` into the prompt on screen and presses its Open button, as a person does. */
async function enter(password: string) {
  const form = await waitPrompt();
  const input = form.querySelector<HTMLInputElement>("[data-testid='office-password-input']")!;
  input.focus();
  input.value = password;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  await sleep(50);
  click(form.querySelector<HTMLElement>("[data-testid='office-password-submit']")!);
}

/** `text` as UTF-16LE bytes (how BIFF8 keeps a non-Latin string). */
const utf16 = (text: string) => new Uint8Array([...text].flatMap((ch) => [ch.charCodeAt(0) & 0xff, ch.charCodeAt(0) >> 8]));
const contains = (hay: Uint8Array, needle: Uint8Array) => {
  outer: for (let i = 0; i + needle.length <= hay.length; i++) {
    for (let j = 0; j < needle.length; j++) if (hay[i + j] !== needle[j]) continue outer;
    return true;
  }
  return false;
};

/** `unlock`: the app's command that opens a file with a password; it rejects with the reason. */
export const encrypted = (unlock: (f: QaDocument, password: string) => Promise<unknown>): Scenario => ({
  ref: "bin-encrypted",
  title: "Password-protected .xls/.doc/.ppt: prompt, wrong password, open, edit saved encrypted, default password, .doc and .ppt, .ppt edit saved encrypted",
  async run(h: Harness) {
    /** The host's verdict on `password` for the file as it is on disk now. */
    async function hostAccepts(projectId: string, rel: string, password: string): Promise<true | string> {
      try {
        await unlock({ projectId, path: rel }, password);
        return true;
      } catch (err) {
        return String(err);
      }
    }

    const p = await projectWith(h, "Encrypted QA", [
      ["xls-crypto", CRYPTO],
      ["xls-velvet", VELVET],
      ["bin-doc-crypto", DOC],
      ["bin-ppt-crypto", PPT],
    ]);
    const projectId = p.project.id;
    const f: SheetFile = { projectId, path: CRYPTO, sheet: SHEET };
    let original = new Uint8Array();

    await h.step("bin9-1", "File .xls có mật khẩu hỏi mật khẩu", "Bấm \"Bang luong.xls\" trong cây file: khung xem hiện hộp \"File có mật khẩu\" với ô mật khẩu, nút Mở và Hủy; không hiện lời \"bỏ mật khẩu trong Excel\" cũ.", async (s) => {
      original = await fileBytes(p.abs(CRYPTO));
      await openFromTree(CRYPTO);
      const form = await waitPrompt();
      s.check(either("office_password_title").some((x) => form.textContent!.includes(x)), `prompt: ${form.textContent?.trim()}`);
      const input = form.querySelector<HTMLInputElement>("[data-testid='office-password-input']");
      s.check(input?.type === "password" && input.getAttribute("autocomplete") === "off", "a masked password field without autocomplete");
      s.check(!!form.querySelector("[data-testid='office-password-cancel']"), "the Cancel button is there");
      s.check(onTop("[data-testid='preview-error-xls']").length === 0, "the old refusal is not shown");
      await s.shot("prompt");
    });

    await h.step("bin9-2", "Sai mật khẩu báo lỗi", "Gõ mật khẩu sai \"sai-roi\" rồi bấm Mở: hộp báo \"Sai mật khẩu. Thử lại.\", ô mật khẩu được xóa trống và file chưa mở.", async (s) => {
      await enter("sai-roi");
      const err = await waitFor(() => prompt()?.querySelector<HTMLElement>("[data-testid='office-password-error']"), "the wrong-password message", 10_000);
      s.check(either("office_password_wrong").includes(err.textContent!.trim()), `message: ${err.textContent?.trim()}`);
      s.check(prompt()!.querySelector<HTMLInputElement>("[data-testid='office-password-input']")!.value === "", "the field is cleared");
      await s.shot("wrong");
    });

    await h.step("bin9-3", "Đúng mật khẩu mở bảng tính", "Gõ đúng mật khẩu và bấm Mở: bảng canvas hiện sheet \"Số liệu\" với dải .xls; A1 đọc \"Mã\", B1 \"Số dư\".", async (s) => {
      await enter(PASSWORD);
      await openXls(CRYPTO, SHEET);
      s.check(!prompt(), "the prompt is gone");
      const t = await displayed(f, 0, 0, 2, 2);
      s.check(t.get("A1")?.text === "Mã" && t.get("B1")?.text === "Số dư", `A1 ${t.get("A1")?.text}, B1 ${t.get("B1")?.text}`);
      await s.shot("opened");
    });

    await h.step("bin9-4", "Sửa ô và lưu: file vẫn có mật khẩu", "Gõ \"Mới\" vào ô C1: ô hiện \"Mới\"; file trên đĩa vẫn là .xls, đã đổi, không chứa chữ \"Mới\" dạng rõ; Host vẫn từ chối mật khẩu sai và nhận mật khẩu đúng cho file đã lưu.", async (s: StepContext) => {
      await typeCell(0, 2, "Mới");
      const t = await displayed(f, 0, 0, 1, 3);
      s.check(t.get("C1")?.text === "Mới", `C1 reads ${t.get("C1")?.text}`);
      const now = await fileBytes(p.abs(CRYPTO));
      s.check(isCompoundFile(now), "the saved file is still an .xls (compound file)");
      s.check(!sameBytes(original, now), "the file bytes changed");
      s.check(!contains(now, utf16("Mới")), "the new text is not on disk in clear");
      const wrong = await hostAccepts(projectId, CRYPTO, "sai-roi");
      s.check(wrong !== true && /crypto_wrong_password/.test(wrong), `a wrong password for the saved file: ${wrong}`);
      s.check((await hostAccepts(projectId, CRYPTO, PASSWORD)) === true, "the same password opens the saved file");
    });

    await h.step("bin9-5", "File mật khẩu mặc định mở không cần hỏi", "Bấm \"Mac dinh.xls\" (mật khẩu mặc định của Excel): bảng canvas mở ngay, không có hộp mật khẩu; A1 đọc \"Mã\".", async (s) => {
      await openXls(VELVET, SHEET);
      s.check(!prompt(), "no password prompt");
      const t = await displayed({ projectId, path: VELVET, sheet: SHEET }, 0, 0, 1, 1);
      s.check(t.get("A1")?.text === "Mã", `A1 reads ${t.get("A1")?.text}`);
    });

    await h.step("bin9-6", "Mở lại file đã sửa thấy thay đổi", "Bấm lại \"Bang luong.xls\": trong cùng phiên file mở bằng khóa đã nhập (không hỏi lại), C1 vẫn là \"Mới\".", async (s) => {
      await openXls(CRYPTO, SHEET);
      const t = await displayed(f, 0, 0, 1, 3);
      s.check(t.get("C1")?.text === "Mới", `C1 reads ${t.get("C1")?.text}`);
    });

    await h.step("bin9-7", ".doc có mật khẩu mở sau khi nhập", "Bấm \"Bao cao mat.doc\": hiện hộp mật khẩu; gõ đúng mật khẩu và bấm Mở: file mở thành trang Word với tiêu đề \"Báo cáo quý\".", async (s) => {
      await openFromTree(DOC);
      await waitPrompt();
      await enter(PASSWORD);
      await wordReady();
      const l = wordView().layout.value!;
      s.check(l.pageCount >= 1, `page count ${l.pageCount}`);
      s.check(l.headings.some((x) => x.text === "Báo cáo quý"), `headings: ${l.headings.map((x) => x.text).join(" | ")}`);
      await s.shot("doc");
    });

    await h.step("bin9-8", ".ppt có mật khẩu mở sau khi nhập", "Bấm \"Trinh chieu mat.ppt\": hiện hộp mật khẩu; gõ đúng mật khẩu và bấm Mở: khung slide mở với 3 ảnh thu nhỏ.", async (s) => {
      await openFromTree(PPT);
      await waitPrompt();
      await enter(PASSWORD);
      await stripShows(3, 20_000);
      s.check(thumbs().length === 3, `thumbnails: ${thumbs().length}`);
      await s.shot("ppt");
    });

    const titles = async () => (await (hostCan("slideLayout")({ projectId, path: PPT }) as Promise<{ slides: Array<{ title: string }> }>)).slides.map((x) => x.title.normalize("NFC"));
    let pptOriginal = new Uint8Array();

    await h.step("bin10-1", "Sửa .ppt có mật khẩu: lưu vẫn có mật khẩu", "Trong \"Trinh chieu mat.ppt\" chọn slide 3 và bấm ⌥↑: slide lên vị trí 2; file trên đĩa vẫn là .ppt, đã đổi, Host vẫn từ chối mật khẩu sai và nhận mật khẩu cũ; Host đọc lại file thấy thứ tự mới.", async (s) => {
      pptOriginal = await fileBytes(p.abs(PPT));
      const before = await titles();
      await pickThumb(2);
      await stripKey("ArrowUp", { alt: true });
      const now = await written(p.abs(PPT), pptOriginal, 3, "the moved slide");
      s.check(isCompoundFile(now), "the saved file is still a .ppt (compound file)");
      const wrong = await hostAccepts(projectId, PPT, "sai-roi");
      s.check(wrong !== true && /crypto_wrong_password/.test(wrong), `a wrong password for the saved file: ${wrong}`);
      s.check((await hostAccepts(projectId, PPT, PASSWORD)) === true, "the same password opens the saved file");
      const order = await titles();
      s.check(order.length === 3 && order[1] === before[2] && order[2] === before[1], `order: ${before.join(" | ")} -> ${order.join(" | ")}`);
      s.check(!prompt(), "no second password prompt");
      s.check(thumbs().length === 3, `thumbnails: ${thumbs().length}`);
      await s.shot("ppt-edited");
    });

    await h.step("bin10-2", "⌘Z trả lại đúng file có mật khẩu gốc", "Nhấn ⌘Z một lần: slide về chỗ cũ và file trên đĩa giống từng byte bản có mật khẩu ban đầu.", async (s) => {
      const root = viewer()!;
      (document.activeElement as HTMLElement | null)?.blur();
      root.focus({ preventScroll: true });
      press("z", { meta: true }, root);
      const back = await waitFor(async () => {
        const b = await fileBytes(p.abs(PPT));
        return sameBytes(b, pptOriginal) ? b : null;
      }, "the original encrypted bytes", 15_000).catch(() => null);
      s.check(!!back, "the file is byte-identical to the original encrypted .ppt");
      s.check((await hostAccepts(projectId, PPT, PASSWORD)) === true, "and still opens with the same password");
    });
  },
});
