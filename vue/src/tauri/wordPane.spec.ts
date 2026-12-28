// @vitest-environment jsdom
// The real Word editor in its pane, over a Rust side that is not there.
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import type { DisplayList } from "amba-office-render";
import { WordEditor, wordMessages } from "../word";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { defineComponent, h } from "vue";
import { CHAR_W, fakeContext, fakeDocument } from "../word/word.testkit";
import { linedPages } from "../word/wordLines.testkit";
import type { OfficeState, OfficeStateDetails } from "./officeState";
import { activeId, author, closeFile, error, file, files, notice, officeOf, saveCopy, t, tauri, toolbar, wait } from "./shellPort.testkit";

const lists = vi.hoisted(() => new Map<number, unknown>());
vi.mock("amba-office-render", async (orig) => ({
  ...(await orig<typeof import("amba-office-render")>()),
  decodeDisplayList: (bytes: Uint8Array) => lists.get(bytes[0]),
}));
const { isDocument, loadPane } = await import("./panes");
const { default: OfficeEditor } = await import("./OfficeEditor.vue");
const { default: WordPane } = await import("./WordPane.vue");

const NAME = "Plan.docx";
// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Args = Record<string, any>;

/** A document in memory: one version for each write, one copy for each undo. */
function rust(paragraphs = ["First line", "Second line"]) {
  const state = {
    text: [...paragraphs],
    version: 1,
    edits: [] as Args[],
    write: async () => {},
    layout: async () => {},
  };
  const before = new Map<string, string[]>();
  const name = () => `v${state.version}`;
  const draw = () => {
    const doc = fakeDocument(state.text.map((text) => ({ text })), name());
    lists.clear();
    doc.lists.forEach((l, i) => lists.set(i, l));
    return doc.layout;
  };
  const ipc = { layout: vi.fn(async () => (await state.layout(), draw())), page: vi.fn(async (_p: string, _f: string, page: number) => new Uint8Array([page])) };
  const api = linedPages(ipc, (b) => lists.get(b[0]) as DisplayList | undefined, {}) as Args;
  const written = async (args: Args, change: () => object) => {
    await state.write();
    if (args.base !== name() && !String(args.base).includes(`<${name()}>`)) throw { ...error("conflict", "conflict"), currentVersion: name() };
    const copy = [...state.text];
    const done = change();
    const revisionId = `r${++state.version}`;
    before.set(revisionId, copy);
    return { fileVersion: name(), revisionId, ...done };
  };
  const edit = (args: Args) =>
    written(args, () => {
      const e = args.edit;
      state.edits.push(e);
      if (e.kind === "type") {
        const previous = state.text[e.paragraph];
        if (e.expected !== previous) throw error("conflict", "conflict");
        state.text[e.paragraph] = e.text;
        return { paragraph: e.paragraph, previous, text: e.text };
      }
      if (e.kind === "split") {
        const text = Array.from(e.text ?? e.at.expected);
        const parts = [text.slice(0, e.at.offset).join(""), text.slice(e.at.offset).join("")];
        state.text.splice(e.at.paragraph, 1, ...parts);
        return { paragraph: e.at.paragraph, first: parts[0], second: parts[1] };
      }
      return { text: "" };
    });
  tauri.invoke.mockImplementation(async (command: string, a: Args) => {
    if (command === "plugin:amba-office-tauri|word_layout") return api.fetchDocxPageLayout("p", "f", a.markup, a.lines);
    if (command === "plugin:amba-office-tauri|word_layout_update") return { kind: "full", layout: await api.fetchDocxPageLayout("p", "f", a.markup, a.lines) };
    if (command === "plugin:amba-office-tauri|word_page") return api.fetchDocxPage("p", "f", a.page, a.version, a.markup, a.lines);
    if (command === "plugin:amba-office-tauri|word_step") return api.stepDocx("p", "f", a.seen, a.step);
    if (command === "plugin:amba-office-tauri|word_typed_lines") return api.fetchDocxTypedLines("p", "f", a.version, a.typed, a.markup, a.target);
    if (command === "plugin:amba-office-tauri|word_format") return { align: "left", styles: [], list: "none", listLevel: null, bold: false };
    if (command === "plugin:amba-office-tauri|word_check_paragraph") return { fileVersion: a.base, paragraph: a.paragraph, links: [] };
    if (command === "plugin:amba-office-tauri|word_edit") return edit(a);
    if (command === "plugin:amba-office-tauri|undo")
      return written(a, () => {
        state.text = [...before.get(a.revision)!];
        return {};
      });
    if (command === "plugin:amba-office-tauri|save_copy") return { id: "f2", name: "Copy.docx", folder: "Work", format: "docx", readOnly: null };
    return undefined;
  });
  return state;
}

let w: VueWrapper | null = null;
async function settle() {
  for (let i = 0; i < 8; i++) {
    await flushPromises();
    await wait(0);
  }
}
/** The file in its pane, which goes with it, as in the window. */
async function open(over: Parameters<typeof file>[0] = {}) {
  files.push(file({ name: NAME, format: "docx", ...over }));
  const shown = files[files.length - 1];
  activeId.value = shown.id;
  w = mount(defineComponent({ setup: () => () => files.map((f) => h(WordPane, { key: f.id, office: officeOf(f), shown: f.id === activeId.value })) }), { attachTo: document.body });
  await settle();
  return shown;
}
const by = (id: string) => w!.find(`[data-testid='${id}']`);
const input = () => by("word-type-input").element as HTMLTextAreaElement;
/** Clicks behind character `index` of a line of the first page. */
async function click(line: number, index: number) {
  const page = w!.find(".wpv-page[data-page='0']").element as HTMLElement;
  const { scale } = w!.findComponent(WordEditor).vm;
  const at = { clientX: (72 + index * CHAR_W + 1) * scale, clientY: (72 + 18 * line + 9) * scale };
  page.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true, cancelable: true, button: 0, ...at }));
  window.dispatchEvent(new MouseEvent("pointerup"));
  await settle();
}
async function type(text: string) {
  for (const data of Array.from(text)) input().dispatchEvent(new InputEvent("beforeinput", { inputType: "insertText", data, bubbles: true, cancelable: true }));
  await settle();
}
async function key(key: string, more: KeyboardEventInit = {}) {
  input().dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...more }));
  await settle();
}
const until = (done: () => void) => vi.waitFor(done, { timeout: 5000, interval: 20 });

beforeEach(() => {
  const { ctx } = fakeContext();
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(() => ctx as never);
  vi.stubGlobal("requestAnimationFrame", (fn: FrameRequestCallback) => (fn(0), 1));
});
afterEach(() => {
  w?.unmount();
  w = null;
  author.value = "";
  vi.restoreAllMocks();
});

describe("a document in its pane", () => {
  it("a .doc that cannot hold an edit offers its .docx copy, and opens it", async () => {
    const doc = rust();
    const plain = tauri.invoke.getMockImplementation()!;
    const copies: Args[] = [];
    tauri.invoke.mockImplementation(async (command: string, a: Args) => {
      if (command !== "plugin:amba-office-tauri|copy_as_newer") return plain(command, a);
      copies.push(a);
      return { id: "f2", name: "Plan.docx", folder: "Work", format: "docx", readOnly: null };
    });
    doc.write = async () => {
      throw { ...error("doc_table_merge_unsupported", "invalid"), message: "doc_table_merge_unsupported: a merged cell" };
    };
    await open({ name: "Plan.doc", format: "doc" });
    expect([by("word-legacy-banner").exists(), by("word-doc-save-copy").exists()]).toEqual([true, false]);
    await click(0, 3);
    await type("x");
    await until(() => expect(by("word-doc-save-copy").exists()).toBe(true));
    // The text stays in sight. The copy is made of what the file has, so the person says first what becomes of it.
    expect(by("word-held-text").text()).toBe("Firxst line");
    await by("word-held-discard").trigger("click");
    await settle();
    await by("word-doc-save-copy").trigger("click");
    await until(() => expect(copies).toEqual([{ id: "f1", unprotected: false }]));
    expect(files.map((f) => f.name)).toEqual(["Plan.doc", "Plan.docx"]);
  });

  it("puts in the picture a person picks, as bytes", async () => {
    rust();
    const plain = tauri.invoke.getMockImplementation()!;
    const [answers, put] = [[[], [1, 2, 3]], [] as Args[]];
    tauri.invoke.mockImplementation(async (command: string, a: Args) => {
      if (command === "plugin:amba-office-tauri|pick_picture") return new Uint8Array(answers.shift()!).buffer;
      if (command !== "plugin:amba-office-tauri|word_insert_picture") return plain(command, a);
      put.push(a);
      return { fileVersion: a.base, revisionId: null };
    });
    await open();
    await click(0, 5);
    const press = async () => {
      (w!.find("[data-tool-tab] [data-testid='fb-insertImage']").element as HTMLElement).click();
      await settle();
    };
    await press();
    expect([answers.length, put]).toEqual([1, []]);
    await press();
    await until(() => expect(put).toHaveLength(1));
    expect(put[0]).toMatchObject({ id: "f1", at: { paragraph: 0, offset: 5 }, bytes: [1, 2, 3] });
  });

  it("has the toolbar the app wants, also when that changes", async () => {
    rust();
    toolbar.value = { word: { hide: ["pageSetup"] }, sheet: { hide: ["font"] } };
    await open();
    const has = () => ["pageSetup", "font"].map((id) => w!.findAll("[data-tool-tab] [data-testid]").some((c) => c.attributes("data-testid") === `fb-${id}`));
    expect(has()).toEqual([false, true]);
    toolbar.value = {};
    await settle();
    expect(has()).toEqual([true, true]);
  });

  it("opens in the Word editor, a workbook in the sheet editor", async () => {
    expect([isDocument({ format: "docx" }), isDocument({ format: "xlsx" }), isDocument({ format: "constructor" })]).toEqual([true, false, false]);
    expect(["doc", "ppt", "xls"].map((format) => isDocument({ format }))).toEqual([true, true, false]);
    expect([await loadPane({ format: "docx" }) === WordPane, await loadPane({ format: "xlsx" }) === WordPane]).toEqual([true, false]);
  });

  it("is shown, typed in and saved after a pause, and the typing is undone and redone", async () => {
    const state = rust();
    const shown = await open();
    expect(by("word-pages-indicator").text()).toContain("1");
    await click(0, 5);
    await type(" new");
    await until(() => expect(state.text).toEqual(["First new line", "Second line"]));
    expect(state.edits[0]).toMatchObject({ kind: "type", paragraph: 0, expected: "First line", text: "First new line" });
    await settle();
    expect(shown.unsaved).toBe(false);
    await key("z", { metaKey: true });
    await until(() => expect(state.text[0]).toBe("First line"));
    await key("z", { metaKey: true, shiftKey: true });
    await until(() => expect(state.text[0]).toBe("First new line"));
  });

  it("undoes and redoes from the toolbar as the keys do, text that is not written yet too", async () => {
    const state = rust();
    await open();
    await click(0, 5);
    await type(" new");
    await by("fb-undo").trigger("click");
    await until(() => expect(state.text).toEqual(["First line", "Second line"]));
    await settle();
    expect(input().value.includes("new")).toBe(false);
    expect(document.activeElement).toBe(input());
    await by("fb-redo").trigger("click");
    await until(() => expect(state.text[0]).toBe("First new line"));
  });

  it("starts a paragraph with Enter, and formats", async () => {
    const state = rust();
    await open();
    await click(0, 5);
    await key("Enter");
    await until(() => expect(state.text).toEqual(["First", " line", "Second line"]));
    await key("a", { metaKey: true });
    await key("b", { metaKey: true });
    await until(() => expect(state.edits.some((e) => e.kind === "format")).toBe(true));
    expect(state.edits.find((e) => e.kind === "format")).toMatchObject({ range: { from: 0, fromOffset: 0, to: 2 }, change: { bold: true } });
  });

  it("writes the last words before it closes", async () => {
    const state = rust();
    await open();
    await click(1, 11);
    await type("!");
    await closeFile("f1");
    expect([state.text[1], files.length]).toEqual(["Second line!", 0]);
    expect(tauri.invoke).toHaveBeenCalledWith("plugin:amba-office-tauri|close", { id: "f1" });
  });

  it("is saved with its last words when the editor goes on to a file that is only shown", async () => {
    const state = rust();
    const one = (id: string) => ({ id, name: `${id}.docx`, folder: "Work", format: "docx", readOnly: null });
    w = mount(OfficeEditor, { props: { file: one("first") }, attachTo: document.body });
    const now = () => (w!.emitted("state")!.at(-1) as [OfficeState, OfficeStateDetails]);
    await until(() => expect(by("word-pages-indicator").exists()).toBe(true));
    await settle();
    await click(0, 5);
    // Not a moment between the last letter and the next file.
    input().dispatchEvent(new InputEvent("beforeinput", { inputType: "insertText", data: "!", bubbles: true, cancelable: true }));
    await w.setProps({ file: one("second"), readOnly: true });
    await until(() => expect([now()[0], now()[1].file?.id]).toEqual(["read-only", "second"]));
    expect(state.edits).toEqual([expect.objectContaining({ kind: "type", text: "First! line" })]);
  });

  describe("in the editor of an app", () => {
    const one = (id: string) => ({ id, name: `${id}.docx`, folder: "Work", format: "docx", readOnly: null });
    const letter = (data: string) => input().dispatchEvent(new InputEvent("beforeinput", { inputType: "insertText", data, bubbles: true, cancelable: true }));
    const now = () => (w!.emitted("state")!.at(-1) as [OfficeState, OfficeStateDetails]);
    async function openIn() {
      w = mount(OfficeEditor, { props: { file: one("first") }, attachTo: document.body });
      await until(() => expect(by("word-pages-indicator").exists()).toBe(true));
      await settle();
      await click(0, 5);
    }

    it("is saved with its last words before `readOnly` alone locks it", async () => {
      const state = rust();
      await openIn();
      letter("!");
      await w!.setProps({ readOnly: true });
      await until(() => expect(now()[0]).toBe("read-only"));
      expect([state.text[0], by("word-held").exists()]).toEqual(["First! line", false]);
      letter("?");
      await wait(100);
      expect(state.text[0]).toBe("First! line");
      await w!.setProps({ readOnly: false });
      expect(now()[0]).toBe("saved");
    });

    it("is locked once a text that the file refused is discarded", async () => {
      const state = rust();
      await openIn();
      state.write = async () => {
        throw error("write");
      };
      letter("!");
      await w!.setProps({ readOnly: true });
      await until(() => expect(by("word-held-text").text()).toBe("First! line"));
      expect(now()[0]).toBe("not-saved");
      await by("word-held-discard").trigger("click");
      await until(() => expect(now()[0]).toBe("read-only"));
      expect(state.text[0]).toBe("First line");
    });

    it("goes on to the other file once a comment is sent", async () => {
      const state = rust();
      await openIn();
      await click(0, 0);
      await key("a", { metaKey: true });
      await key("m", { ctrlKey: true, altKey: true, code: "KeyM" });
      await by("word-comment-draft-input").setValue("Why?");
      await w!.setProps({ file: one("second") });
      await wait(100);
      expect(now()[1].file?.id).toBe("first");
      await by("word-comment-submit").trigger("click");
      await until(() => expect(now()[1].file?.id).toBe("second"));
      expect(state.edits).toContainEqual(expect.objectContaining({ kind: "addComment", text: "Why?" }));
    });

    it("is closed only after all its last writes when it goes without being asked", async () => {
      const state = rust();
      await openIn();
      const answer = tauri.invoke.getMockImplementation()!;
      const order: string[] = [];
      tauri.invoke.mockImplementation(async (c: string, a: Args) => {
        const name = c.replace("plugin:amba-office-tauri|", "");
        if (name === "word_edit" || name === "close") order.push(name);
        if (name !== "close" && order.includes("close")) throw error("not_open");
        await wait(40);
        return answer(c, a);
      });
      letter("!");
      input().dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
      letter("a");
      w!.unmount();
      w = null;
      await until(() => expect(order).toContain("close"));
      await wait(200);
      expect(state.text).toEqual(["First!", "a line", "Second line"]);
      expect(order.indexOf("close")).toBe(order.length - 1);
    });
  });

  it("stays open with a text the file refuses, which stays in its place until it is saved or discarded", async () => {
    const state = rust();
    await open();
    await click(1, 11);
    await type("!");
    state.write = async () => {
      throw error("write");
    };
    for (let i = 0; i < 2; i++) {
      await closeFile("f1");
      expect([files.length, notice.value?.text]).toEqual([1, t("stays_open", { name: NAME })]);
      await settle();
      expect(by("word-held-text").text()).toBe("Second line!");
    }
    // The reason is in the person's words, not in those of the Rust side.
    expect(w!.text()).toContain(t("error_write"));
    await by("word-held-discard").trigger("click");
    await settle();
    await closeFile("f1");
    expect([files.length, state.text[1]]).toEqual([0, "Second line"]);
  });

  it("does not say that all is saved while a refused text stands in its bar, also after a later write", async () => {
    const state = rust();
    author.value = "Ada";
    const shown = await open();
    await click(1, 11);
    await type("!");
    state.write = async () => {
      throw error("write");
    };
    await closeFile("f1");
    await settle();
    expect([by("word-held-text").text(), shown.unsaved]).toEqual(["Second line!", true]);
    state.write = async () => {};
    // Accepting tracked changes writes beside the text that waits.
    await w!.findComponent(WordEditor).vm.review.accept("all");
    await settle();
    expect(state.edits.map((e) => e.kind)).toEqual(["review"]);
    expect([by("word-held-text").exists(), shown.unsaved]).toEqual([true, true]);
    await by("word-held-discard").trigger("click");
    await settle();
    expect(shown.unsaved).toBe(false);
  });

  it("stays open while the file is held, with the text in its place", async () => {
    const state = rust();
    await open();
    await click(1, 11);
    await type("!");
    state.write = async () => {
      throw error("busy", "busy");
    };
    await closeFile("f1");
    await settle();
    expect([files.length, state.text[1], by("word-held-text").text()]).toEqual([1, "Second line", "Second line!"]);
  });

  it("says that another program has the file open, and offers the text until it is saved", async () => {
    const state = rust();
    await open();
    await click(1, 11);
    state.write = async () => {
      throw error("open_elsewhere", "busy");
    };
    await type("!");
    await until(() => expect(w!.text()).toContain(t("error_open_elsewhere")));
    await closeFile("f1");
    await settle();
    expect([files.length, by("word-held-text").text(), by("word-held-why").text()]).toEqual([1, "Second line!", t("error_open_elsewhere")]);
    state.write = async () => {};
    await until(() => expect(by("word-held-save").attributes("disabled")).toBeUndefined());
    await by("word-held-save").trigger("click");
    await settle();
    expect([state.text[1], by("word-held").exists(), files[0].unsaved]).toEqual(["Second line!", false, false]);
  }, 15_000);

  it("saves a copy with the last words in it", async () => {
    const state = rust();
    await open();
    await click(0, 0);
    await type("My ");
    let had = "";
    const answer = tauri.invoke.getMockImplementation()!;
    tauri.invoke.mockImplementation(async (c: string, a: Args) => {
      if (c === "plugin:amba-office-tauri|save_copy") had = state.text[0];
      return answer(c, a);
    });
    await saveCopy("f1");
    expect([had, activeId.value]).toEqual(["My First line", "f2"]);
  });

  it("does not close over a comment that is not sent", async () => {
    const state = rust();
    author.value = "Ada";
    await open();
    await click(0, 0);
    await key("a", { metaKey: true });
    await key("m", { ctrlKey: true, altKey: true, code: "KeyM" });
    await by("word-comment-draft-input").setValue("Why?");
    await closeFile("f1");
    expect([files.length, notice.value?.text]).toEqual([1, t("comment_waits", { name: NAME, value: "Why?" })]);
    await by("word-comment-submit").trigger("click");
    await until(() => expect(state.edits).toContainEqual(expect.objectContaining({ kind: "addComment", text: "Why?", author: "Ada" })));
    await settle();
    await closeFile("f1");
    expect(files).toEqual([]);
  });

  it("saves a PDF of what is typed, with its name said, and nothing after Cancel", async () => {
    const state = rust();
    const plain = tauri.invoke.getMockImplementation()!;
    const asked: Args[] = [];
    let pdf: object | null = null;
    tauri.invoke.mockImplementation(async (command: string, a: Args) => {
      if (command !== "plugin:amba-office-tauri|word_export_pdf") return plain(command, a);
      asked.push({ ...a, text: state.text[0] });
      return pdf;
    });
    await open();
    await by("tool-tab-view").trigger("click");
    await by("word-export-pdf").trigger("click");
    await until(() => expect(asked).toHaveLength(1));
    await settle();
    expect(notice.value).toBeNull();
    await click(0, 10);
    await type("!");
    pdf = { name: "Plan.pdf", missingScripts: [] };
    await by("word-export-pdf").trigger("click");
    await until(() => expect(notice.value?.text).toBe(t("pdf_saved", { name: "Plan.pdf" })));
    expect(asked[1]).toMatchObject({ id: "f1", language: "en", text: "First line!" });
    expect(typeof asked[1].markup).toBe("boolean");
  });

  it("offers no PDF in an app without the PDF writer", async () => {
    rust();
    await open({ leftOut: ["pdf"] });
    await by("tool-tab-view").trigger("click");
    expect(by("word-export-pdf").exists()).toBe(false);
  });

  it("says that a change cannot be made without speaking of a sheet", async () => {
    const state = rust();
    await open();
    await click(1, 11);
    state.write = async () => {
      throw error("edit");
    };
    await type("!");
    await until(() => expect(w!.text()).toContain(t("error_invalid")));
    expect(w!.text()).not.toContain(t("error_edit"));
  });

  it("asks for the password of the file and shows it with the right one", async () => {
    const state = rust();
    let locked = true;
    state.layout = async () => {
      if (locked) throw error("password", "invalid");
    };
    const known = tauri.invoke.getMockImplementation()!;
    tauri.invoke.mockImplementation(async (command: string, a: Args) => {
      if (command === "plugin:amba-office-tauri|has_password") return !locked;
      if (command !== "plugin:amba-office-tauri|unlock") return known(command, a);
      if (a.password !== "right one") throw error("crypto_wrong_password", "invalid");
      locked = false;
    });
    const shown = await open();
    expect(by("office-password-name").text()).toBe(NAME);
    for (const password of ["wrong one", "right one"]) {
      expect(document.activeElement).toBe(by("office-password-input").element);
      await by("office-password-input").setValue(password);
      await by("office-password-prompt").trigger("submit");
      await settle();
    }
    expect(w!.find(".wpv-page").exists()).toBe(true);
    expect([shown.password, shown.unread]).toEqual([true, false]);
  });

  it("is only shown when it is read-only, and says why it cannot be shown at all", async () => {
    const state = rust();
    await open({ readOnly: "disk" });
    expect(by("word-locked-tip").attributes("data-help")).toMatch(/save a copy to edit/);
    await click(0, 5);
    if (by("word-type-input").exists()) await type("x");
    await wait(50);
    expect(state.edits).toEqual([]);
    w!.unmount();
    files.splice(0);

    state.layout = async () => {
      throw error("unreadable");
    };
    const shown = await open();
    expect(w!.find("[role='alert']").text()).toBe(t("error_unreadable"));
    expect(shown.unread).toBe(true);
    // Another program repaired it.
    state.layout = async () => {};
    shown.outside = "v9";
    await settle();
    expect(shown.unread).toBe(false);
    expect(w!.find("[role='alert']").exists()).toBe(false);
    expect(by("word-pages-viewer").exists()).toBe(true);
  });

  it("has its words and its zoom", async () => {
    rust();
    await open();
    expect(w!.html()).toContain(wordMessages.word_pages_sidebar);
    const zoom = () => parseInt(by("word-pages-zoom").text(), 10);
    const before = zoom();
    await by("word-pages-zoom-in").trigger("click");
    expect(zoom()).toBeGreaterThan(before);
  });
});
