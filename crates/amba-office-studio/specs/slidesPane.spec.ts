// @vitest-environment jsdom
// The real slide editor in its pane, with the page around it, over a Rust side that is not there. It
// stands outside `src` for the package's test kit, which the package does not deliver.
import { NUMBERS_EN_US } from "amba-office-render";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import type { DisplayList } from "amba-office-render";
import { SlideEditor } from "amba-office-vue/slides";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { CHAR_W, fakeDeck } from "../../../vue/src/slides/slides.testkit";
import { fakeContext } from "../../../vue/src/word/word.testkit";
import type { deckCommands, EditorTextKey } from "amba-office-vue/tauri/internal";
import { computed } from "vue";
import type { TextKey } from "../src/i18n";

const tauri = vi.hoisted(() => ({ invoke: vi.fn(), heard: new Map<string, (e: { payload: unknown }) => void>(), lists: [] as unknown[] }));
vi.mock("@tauri-apps/api/core", async (orig) => ({ ...(await orig<object>()), invoke: tauri.invoke }));
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: () => ({ label: "main" }) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async (name: string, cb: (e: { payload: unknown }) => void) => (tauri.heard.set(name, cb), () => {}) }));
vi.mock("amba-office-render", async (orig) => ({ ...(await orig<typeof import("amba-office-render")>()), decodeDisplayList: (bytes: Uint8Array) => tauri.lists[bytes[0]] as DisplayList }));
vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });

const { default: App } = await import("../src/App.vue");
const { activeId, closeFile, files, notice, saveCopy } = await import("../src/host/files");
const { catalogues, chooseLanguage, language, t: windowT } = await import("../src/i18n");
const { loadedTexts, loadTexts, wordsOf } = await import("amba-office-vue/tauri/internal");
await loadTexts("vi");
const editorWords = wordsOf(computed(() => loadedTexts(language.value)));
/** A text of the window or of an editor. */
const t = (key: TextKey | EditorTextKey, params?: Record<string, string>) => (key in catalogues.en ? windowT(key as TextKey, params) : editorWords.t(key as EditorTextKey, params));

type DeckEdit = Parameters<typeof deckCommands.edit>[1];
const DECK = { id: "f1", name: "Plan.pptx", folder: "Work", format: "pptx", readOnly: null as null | "disk" };
const error = (kind: string, code: string, more = {}) => ({ kind, code, message: `${code} in English`, currentVersion: null, ...more });

/** The deck as the Rust side has it. `write` may be slow or fail. */
const rust = { title: "", version: 1, edits: [] as DeckEdit[], write: async () => {}, layout: async () => {}, undo: new Map<string, string>(), opened: [] as object[] };
const versionOf = () => `v${rust.version}`;
const calls = (command: string) => tauri.invoke.mock.calls.filter(([name]) => name === command);

async function answer(command: string, args: { id: string; slide: number; edit: DeckEdit; base: string; revision: string }): Promise<unknown> {
  if (command === "studio_startup") return { opened: { files: rust.opened, failed: [] }, language: "en" };
  if (command === "plugin:amba-office-tauri|deck_layout") {
    await rust.layout();
    const deck = fakeDeck([{ title: rust.title, body: ["Growth"], picture: true }, { title: "Next" }], versionOf());
    tauri.lists = deck.lists;
    return deck.layout;
  }
  if (command === "plugin:amba-office-tauri|tabs") return (await rust.layout(), { sheets: [{ name: "Jan", state: "visible", tabColor: null, chart: false }], activeTab: 0 });
  if (command === "plugin:amba-office-tauri|deck_slide") return new Uint8Array([args.slide]);
  if (command === "plugin:amba-office-tauri|deck_layouts") return { layouts: [], slideLayouts: [1, 1] };
  if (command === "plugin:amba-office-tauri|deck_format") return { bold: false, italic: false, underline: false, strike: false, size: 24, color: null, font: "Arial", align: "left", bullet: false, level: 0 };
  if (command === "plugin:amba-office-tauri|save_copy") return { ...DECK, id: "f2", name: "Plan copy.pptx" };
  if (command !== "plugin:amba-office-tauri|deck_edit" && command !== "plugin:amba-office-tauri|undo") return undefined;
  await rust.write();
  if (args.base !== versionOf()) throw error("conflict", "conflict", { currentVersion: versionOf() });
  const before = rust.title;
  const revisionId = `r${++rust.version}`;
  if (command === "plugin:amba-office-tauri|undo") rust.title = rust.undo.get(args.revision)!;
  else {
    rust.edits.push(args.edit);
    if (args.edit.kind === "text" && args.edit.at.shapeId === 2) rust.title = args.edit.text;
  }
  rust.undo.set(revisionId, before);
  return { fileVersion: versionOf(), revisionId, ...(command === "plugin:amba-office-tauri|deck_edit" && args.edit.kind === "text" ? { previous: before, text: args.edit.text, paragraphs: 1 } : {}) };
}

let w: VueWrapper | null = null;
const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
async function settle() {
  for (let i = 0; i < 6; i++) {
    await flushPromises();
    await wait(0);
  }
}
async function open(over: object = {}) {
  rust.opened = [{ ...DECK, ...over }];
  w = mount(App, { attachTo: document.body });
  // Its editor is loaded for the first file that needs it.
  await vi.waitFor(() => expect(files.some((f) => f.state !== "opening")).toBe(true), 20_000);
  await settle();
}
const by = (id: string) => w!.find(`[data-testid='${id}']`);
const input = () => w!.find<HTMLTextAreaElement>("[data-testid='slide-typing-input']");
const scale = () => (w!.findComponent(SlideEditor).vm as unknown as { scale: number }).scale;
/** On the slide, in its points. */
const at = (x: number, y: number) => ({ clientX: x * scale(), clientY: y * scale(), button: 0 });

/** Puts the caret into the title (at x 60, y 40) and types over it. */
async function type(text: string) {
  await by("slides-main").trigger("dblclick", at(60 + 2 * CHAR_W, 55));
  await settle();
  const el = input().element;
  el.value = text;
  el.setSelectionRange(text.length, text.length);
  await input().trigger("input");
}
const pointer = (type: string, x: number, y: number) => new MouseEvent(type, { bubbles: true, cancelable: true, ...at(x, y) });
async function pickPicture() {
  by("slides-main").element.dispatchEvent(pointer("pointerdown", 700, 300));
  window.dispatchEvent(pointer("pointerup", 700, 300));
  await settle();
}

/** The window asks to close; what the page answers. */
async function closeWindow() {
  tauri.heard.get("studio-closing")!({ payload: null });
  await vi.waitFor(() => expect(calls("studio_close_ready").length).toBe(1), 6000);
  return calls("studio_close_ready")[0][1].ready;
}

beforeEach(() => {
  Object.assign(rust, { title: "Results", version: 1, edits: [], write: async () => {}, layout: async () => {}, undo: new Map() });
  tauri.invoke.mockReset().mockImplementation(answer);
  chooseLanguage("en");
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(() => fakeContext().ctx as never);
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
});
afterEach(async () => {
  w?.unmount();
  w = null;
  await settle();
  files.splice(0);
  notice.value = null;
});

describe("a deck in the studio", () => {
  it("opens in the slide editor", async () => {
    await open();
    expect(by("slides-indicator").text()).toContain("1");
    // The first slides are asked for. Here they are the whole deck, which is not read again.
    expect(calls("plugin:amba-office-tauri|deck_layout").map(([, args]) => args)).toEqual([{ id: "f1", first: 12, locale: { language: "en", numbers: NUMBERS_EN_US } }]);
    expect(w!.find("[data-testid='studio-state']").text()).toContain(t("saved"));
    expect(calls("plugin:amba-office-tauri|tabs")).toEqual([]);
  });

  it("shows the first slides of a long deck, then asks for the whole layout", async () => {
    let read = () => {};
    const whole = new Promise<void>((done) => (read = done));
    tauri.invoke.mockImplementation(async (command: string, args: Parameters<typeof answer>[1] & { first?: number }) => {
      if (command === "plugin:amba-office-tauri|deck_layout" && !args.first) await whole;
      const got = await answer(command, args);
      if (command !== "plugin:amba-office-tauri|deck_layout" || !args.first) return got;
      const deck = got as ReturnType<typeof fakeDeck>["layout"];
      return { ...deck, slideCount: 1, slides: deck.slides.slice(0, 1), texts: deck.texts.filter((x) => x.slide < 1), partial: 2 };
    });
    const shown = () => Number(by("slides-thumbs").attributes("data-slide-count"));
    await open();
    const locale = { language: "en", numbers: NUMBERS_EN_US };
    expect(calls("plugin:amba-office-tauri|deck_layout").map(([, args]) => args)).toEqual([{ id: "f1", first: 12, locale }, { id: "f1", locale }]);
    expect(shown()).toBe(1);
    read();
    await settle();
    expect(shown()).toBe(2);
    expect(calls("plugin:amba-office-tauri|deck_layout")).toHaveLength(2);
  });

  it("writes typed text, and undoes it", async () => {
    await open();
    await type("Results 2027");
    await input().trigger("blur");
    await settle();
    expect(rust.edits).toEqual([{ kind: "text", at: { slide: 1, shapeId: 2, cell: null, para: 0 }, text: "Results 2027" }]);
    await by("slide-deck-viewer").trigger("keydown", { key: "z", metaKey: true });
    await settle();
    expect(calls("plugin:amba-office-tauri|undo")[0][1]).toEqual({ id: "f1", revision: "r2", base: "v2" });
    expect(rust.title).toBe("Results");
  });

  it("formats selected text", async () => {
    await open();
    await by("slides-main").trigger("dblclick", at(60 + 2 * CHAR_W, 55));
    await settle();
    input().element.setSelectionRange(0, 7);
    await input().trigger("select");
    await input().trigger("keydown", { key: "b", metaKey: true });
    await settle();
    expect(rust.edits).toEqual([{ kind: "format", at: { slide: 1, shapeId: 2, cell: null, para: 0 }, from: 0, to: 7, change: { bold: true } }]);
  });

  it("moves a shape", async () => {
    await open();
    await pickPicture();
    by("slide-xfrm-box").element.dispatchEvent(pointer("pointerdown", 700, 300));
    window.dispatchEvent(pointer("pointermove", 720, 310));
    window.dispatchEvent(pointer("pointerup", 720, 310));
    await settle();
    expect(rust.edits).toEqual([{ kind: "transform", shape: { slide: 1, shapeId: 90 }, frame: { x: 620 * 12700, y: 210 * 12700, cx: 300 * 12700, cy: 200 * 12700, rot: 0 } }]);
  });

  it("draws the deck again when another program changed it", async () => {
    await open();
    rust.title = "From outside";
    rust.version = 7;
    tauri.heard.get("amba-office://file-changed")!({ payload: { id: "f1", fileVersion: "v7" } });
    await settle();
    await type("Mine");
    await input().trigger("blur");
    await settle();
    expect(calls("plugin:amba-office-tauri|deck_edit")[0][1].base).toBe("v7");
  });

  it("only shows a file the disk protects", async () => {
    await open({ readOnly: "disk" });
    expect(by("tool-tab-insert").exists()).toBe(false);
    await by("slides-main").trigger("dblclick", at(80, 55));
    expect(input().exists()).toBe(false);
  });

  it("says why a deck cannot be shown", async () => {
    const log = vi.spyOn(console, "error").mockImplementation(() => {});
    rust.layout = async () => {
      throw error("invalid", "crypto_unsupported");
    };
    await open();
    expect(w!.find(".pane-state").text()).toBe(t("error_crypto_unsupported"));
    log.mockRestore();
  });

  it.each([
    ["deck", {}],
    ["workbook", { name: "Book.xlsx", format: "xlsx" }],
    ["workbook that is read-only", { name: "Book.xlsx", format: "xlsx", readOnly: "disk" }],
  ])("nothing is called saved while a %s cannot be shown, and no copy is offered", async (_, over) => {
    rust.layout = async () => {
      throw error("invalid", "unreadable");
    };
    await open(over);
    expect(w!.find(".pane-state").text()).toBe(t("error_unreadable"));
    expect(by("studio-state").exists()).toBe(false);
    expect((by("studio-save-copy").element as HTMLButtonElement).disabled).toBe(true);
    // Another program repaired it.
    rust.layout = async () => {};
    tauri.heard.get("amba-office://file-changed")!({ payload: { id: "f1", fileVersion: "v9" } });
    await settle();
    expect(w!.find(".pane-state").exists()).toBe(false);
    expect(by("studio-state").exists()).toBe(true);
    expect((by("studio-save-copy").element as HTMLButtonElement).disabled).toBe(false);
  });

  it("asks for the password of a workbook without calling it saved", async () => {
    rust.layout = async () => {
      throw error("invalid", "password");
    };
    await open({ name: "Book.xlsx", format: "xlsx" });
    expect(w!.find(".pane-password").exists()).toBe(true);
    expect(by("studio-state").exists()).toBe(false);
  });

  it.each([
    ["deck", {}],
    ["workbook", { name: "Book.xlsx", format: "xlsx" }],
  ])("a %s opens with its password, and its tab says that a save keeps it", async (_, over) => {
    let locked = true;
    rust.layout = async () => {
      if (locked) throw error("invalid", "password");
    };
    const secret = `made-up ${Math.random()}`;
    const known = tauri.invoke.getMockImplementation()!;
    tauri.invoke.mockImplementation(async (command: string, args: { password: string }) => {
      if (command === "plugin:amba-office-tauri|has_password") return !locked;
      if (command !== "plugin:amba-office-tauri|unlock") return known(command, args);
      if (args.password !== secret) throw error("invalid", "crypto_wrong_password");
      locked = false;
    });
    await open(over);
    const field = () => by("office-password-input").element as HTMLInputElement;
    const give = async (password: string) => {
      await by("office-password-input").setValue(password);
      await by("office-password-prompt").trigger("submit");
      await settle();
    };
    expect(document.activeElement).toBe(field());
    expect(by("studio-file-lock").exists()).toBe(false);
    await give("nope");
    expect(by("office-password-error").exists()).toBe(true);
    expect([document.activeElement === field(), field().value]).toEqual([true, ""]);
    await give(secret);
    expect(w!.find(".pane-password").exists()).toBe(false);
    expect(by("studio-file-lock").attributes("aria-label")).toBe(t("has_password"));
    expect(w!.find(".office-pane")!.element.contains(document.activeElement)).toBe(true);
    expect(calls("plugin:amba-office-tauri|unlock_cancel")).toEqual([]);
    const others = tauri.invoke.mock.calls.filter(([c]) => c !== "plugin:amba-office-tauri|unlock");
    expect(JSON.stringify([document.documentElement.outerHTML, others, files, notice.value])).not.toContain(secret);
  });

  it("a workbook shows nothing but the box until it is open, and then its grid has the focus", async () => {
    let why: string | null = "password";
    let answerTry = () => {};
    rust.layout = async () => {
      if (why) throw error("invalid", why);
    };
    const known = tauri.invoke.getMockImplementation()!;
    let refusal = "crypto_wrong_password";
    tauri.invoke.mockImplementation((command: string, args: object) =>
      command === "plugin:amba-office-tauri|unlock" ? new Promise<void>((done, fail) => (answerTry = () => (why ? fail(error("invalid", refusal)) : done()))) : known(command, args),
    );
    /** Neither seen nor reached (the page's test browser keeps `inert` as text): the format bar, the formula bar, the grid and the sheets with their "+". */
    const editor = () => [by("canvas-sheet-viewer").isVisible(), !by("canvas-sheet-viewer").element.closest("[inert='true']")];
    const nothingElse = () => expect([...editor(), by("canvas-sheet-viewer").element.contains(w!.find(".pane-state").element)]).toEqual([false, false, false]);
    const submit = async (password: string) => {
      await by("office-password-input").setValue(password);
      await by("office-password-prompt").trigger("submit");
      await settle();
    };
    await open({ name: "Book.xlsx", format: "xlsx" });
    nothingElse();
    expect(document.activeElement).toBe(by("office-password-input").element);
    await submit("nope");
    nothingElse();
    answerTry();
    await settle();
    nothingElse();
    await submit("right");
    why = null;
    answerTry();
    await settle();
    expect(w!.find(".pane-state").exists()).toBe(false);
    expect(editor()).toEqual([true, true]);
    expect(by("canvas-scroller").element.contains(document.activeElement)).toBe(true);
    // Another program gave it another password, one that is not supported.
    [why, refusal] = ["password", "crypto_unsupported"];
    tauri.heard.get("amba-office://file-changed")!({ payload: { id: "f1", fileVersion: "v9" } });
    await settle();
    nothingElse();
    await submit("right");
    answerTry();
    await settle();
    expect(by("office-password-closed").exists()).toBe(true);
    nothingElse();
  });

  it("a workbook that cannot be read shows the reason alone", async () => {
    rust.layout = async () => {
      throw error("invalid", "crypto_unsupported");
    };
    await open({ name: "Book.xlsx", format: "xlsx" });
    expect(w!.find(".pane-state").text()).toBe(t("error_crypto_unsupported"));
    expect(by("canvas-sheet-viewer").isVisible()).toBe(false);
  });

  it("Cancel stops the try on the Rust side too, and the file stays closed", async () => {
    rust.layout = async () => {
      throw error("invalid", "password");
    };
    const known = tauri.invoke.getMockImplementation()!;
    tauri.invoke.mockImplementation((command: string, args: object) => (command === "plugin:amba-office-tauri|unlock" ? new Promise(() => {}) : known(command, args)));
    await open();
    await by("office-password-input").setValue("slow");
    await by("office-password-prompt").trigger("submit");
    await by("office-password-input").trigger("keydown", { key: "Escape" });
    await settle();
    const [[, { attempt }]] = calls("plugin:amba-office-tauri|unlock") as [string, { attempt: number }][];
    expect(calls("plugin:amba-office-tauri|unlock_cancel")).toEqual([["plugin:amba-office-tauri|unlock_cancel", { id: "f1", attempt }]]);
    expect(by("office-password-locked").exists()).toBe(true);
  });

  it("says why a write failed, in the person's language and not of cells", async () => {
    await open();
    chooseLanguage("vi");
    await settle();
    await pickPicture();
    rust.write = async () => {
      throw error("invalid", "edit");
    };
    await by("slide-deck-viewer").trigger("keydown", { key: "Delete" });
    await settle();
    expect(by("slides-edit-notice").text()).toContain(t("error_invalid"));
    // The editor says it; the bar does not claim that all is saved.
    expect(w!.find("[data-testid='studio-state']").exists()).toBe(false);
  });
});

describe("closing a deck", () => {
  it("writes what is typed first, and closes", async () => {
    await open();
    await type("Last words");
    await closeFile("f1");
    expect(rust.title).toBe("Last words");
    expect(files).toEqual([]);
    await settle();
    expect(calls("plugin:amba-office-tauri|close")).toHaveLength(1);
  });

  it("stays open with a text the file refuses now, and shows it: the editor has let it go", async () => {
    await open();
    await type("Precious");
    rust.write = async () => {
      throw error("failed", "write");
    };
    await closeFile("f1");
    expect(files).toHaveLength(1);
    expect(notice.value?.text).toBe(`${t("stays_open", { name: "Plan.pptx" })}\n${t("text_dropped", { value: "Precious", place: "Plan.pptx" })}`);
    await closeFile("f1");
    expect(files).toEqual([]);
  });

  it("stays open for a text refused before, until the person discards it", async () => {
    await open();
    await type("Precious");
    rust.write = async () => {
      throw error("failed", "write");
    };
    await input().trigger("blur");
    await settle();
    for (let i = 0; i < 2; i++) {
      await closeFile("f1");
      expect(notice.value?.text).toBe(t("stays_open", { name: "Plan.pptx" }));
      expect(input().element.value).toBe("Precious");
    }
    await by("slides-held-discard").trigger("click");
    await closeFile("f1");
    expect(files).toEqual([]);
    expect(rust.title).toBe("Results");
  });

  it("stays open when a text could not be emptied", async () => {
    await open();
    await type("");
    rust.write = async () => {
      throw error("failed", "write");
    };
    await closeFile("f1");
    expect(files).toHaveLength(1);
  });

  it("writes the speaker notes too", async () => {
    await open();
    const notes = w!.find<HTMLTextAreaElement>("[data-testid='slides-notes-input']");
    notes.element.value = "Say this";
    await notes.trigger("input");
    await closeFile("f1");
    expect(rust.edits).toEqual([{ kind: "notes", slide: 1, text: "Say this" }]);
    expect(files).toEqual([]);
  });

  it("does not say that all is saved while refused notes wait, also after a later write", async () => {
    await open();
    const notes = w!.find<HTMLTextAreaElement>("[data-testid='slides-notes-input']");
    notes.element.value = "Say this";
    await notes.trigger("input");
    rust.write = async () => {
      throw error("failed", "write");
    };
    await notes.trigger("blur");
    await settle();
    expect(files[0].state).toBe("not-saved");
    rust.write = async () => {};
    await pickPicture();
    await by("slide-deck-viewer").trigger("keydown", { key: "Delete" });
    await settle();
    expect(rust.edits.map((e) => e.kind)).toEqual(["delete"]);
    expect(files[0].state).toBe("not-saved");
    await closeFile("f1");
    expect(files).toHaveLength(1);
  });

  it("lets the window close once a slow write has ended", async () => {
    await open();
    await type("Slow");
    rust.write = () => wait(2600) as Promise<void>;
    expect(await closeWindow()).toBe(true);
    expect(rust.title).toBe("Slow");
  }, 10_000);

  it("keeps the window open when text is left, and when the editor hangs without writing", async () => {
    await open();
    await type("Kept");
    rust.write = async () => {
      throw error("busy", "busy");
    };
    expect(await closeWindow()).toBe(false);
    expect(notice.value?.text).toContain("Kept");

    w!.unmount();
    files.splice(0);
    tauri.invoke.mockClear();
    rust.write = async () => {};
    await open();
    await type("First");
    rust.layout = () => new Promise(() => {});
    expect(await closeWindow()).toBe(false);
  }, 10_000);

  it("says that another program has the file open, and offers the text until it is saved", async () => {
    await open();
    await type("Kept");
    rust.write = async () => {
      throw error("busy", "open_elsewhere");
    };
    const words = "Another program has this file open. Close it there, then try again.";
    const until = (done: () => void) => vi.waitFor(done, { timeout: 6000, interval: 20 });
    await until(() => expect(by("slides-held").exists()).toBe(true));
    expect([by("slides-held").text().includes(words), input().element.value, rust.edits]).toEqual([true, "Kept", []]);
    rust.write = async () => {};
    await until(() => expect(by("slides-readonly").exists()).toBe(false));
    await by("slides-held-save").trigger("click");
    await settle();
    expect([rust.title, by("slides-held").exists()]).toEqual(["Kept", false]);
  }, 15_000);

  it("writes what is typed before a copy is saved", async () => {
    await open();
    await type("In the copy");
    await saveCopy("f1");
    const order = tauri.invoke.mock.calls.map(([name]) => name).filter((name) => /edit|copy/.test(name));
    expect(order).toEqual(["plugin:amba-office-tauri|deck_edit", "plugin:amba-office-tauri|save_copy"]);
    expect(activeId.value).toBe("f2");
  });
});

describe("a read-only deck", () => {
  it("says so on typing and on a double-click, not on the keys that turn slides or copy", async () => {
    await open({ readOnly: "disk" });
    const root = by("slide-deck-viewer");
    for (const key of ["ArrowDown", "Home", " ", "Shift", "Escape"]) await root.trigger("keydown", { key });
    await root.trigger("keydown", { key: "c", metaKey: true });
    expect(by("slides-edit-notice").exists()).toBe(false);
    await root.trigger("keydown", { key: "ư" });
    expect(by("slides-edit-notice").text()).toContain("locked");
    w!.unmount();
    files.splice(0);
    await open({ readOnly: "disk" });
    await by("slides-main").trigger("dblclick", at(60 + 2 * CHAR_W, 55));
    expect(by("slides-edit-notice").exists()).toBe(true);
    expect(input().exists()).toBe(false);
    expect(rust.edits).toEqual([]);
  });

  it("the same keys say nothing on a deck that can be written", async () => {
    await open();
    await by("slide-deck-viewer").trigger("keydown", { key: "a" });
    expect(by("slides-edit-notice").exists()).toBe(false);
  });
});

describe("pictures", () => {
  it("are offered beside the tables", async () => {
    await open();
    expect(by("slides-insert-table").exists()).toBe(true);
    expect(by("slides-insert-picture").exists()).toBe(true);
  });
});

describe("the PDF of a deck", () => {
  const PDF = "plugin:amba-office-tauri|deck_export_pdf";
  const answers = (pdf: (() => unknown) | null) => tauri.invoke.mockImplementation((command: string, args: Parameters<typeof answer>[1]) => (command === PDF ? Promise.resolve(pdf?.() ?? null) : answer(command, args)));

  it("is made after the typed text is written, and its name is said", async () => {
    await open();
    await type("Plan for May");
    let edits = -1;
    answers(() => ((edits = rust.edits.length), { name: "Plan.pdf", missingScripts: [] }));
    await by("slides-export-pdf").trigger("click");
    await vi.waitFor(() => expect(notice.value?.text).toBe(t("pdf_saved", { name: "Plan.pdf" })));
    expect(edits).toBe(1);
    expect(calls(PDF)).toHaveLength(1);
    expect(calls(PDF)[0][1]).toMatchObject({ id: "f1", job: { notes: false, slides: null, includeHidden: false } });
  });

  it("says which scripts have no font, and nothing after Cancel", async () => {
    await open();
    answers(null);
    await by("slides-export-pdf").trigger("click");
    await flushPromises();
    expect(notice.value).toBeNull();
    answers(() => ({ name: "Plan.pdf", missingScripts: ["Thai"] }));
    await by("slides-export-pdf").trigger("click");
    await vi.waitFor(() => expect(notice.value?.text).toBe(t("pdf_missing_fonts", { name: "Plan.pdf", scripts: "Thai" })));
  });

  it("is not offered by an app without the PDF writer", async () => {
    await open({ leftOut: ["pdf"] });
    expect(by("slides-export-pdf").exists()).toBe(false);
  });
});
