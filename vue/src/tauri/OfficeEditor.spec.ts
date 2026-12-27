// @vitest-environment jsdom
// The component an app puts on its page, over a Rust side that is not there.
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { defineComponent, h, nextTick, reactive } from "vue";
import { fakeContext } from "../word/word.testkit";
import type { OfficeApp } from "./office";
import type { OfficeState, OfficeStateDetails } from "./officeState";
import type { OfficeFile } from "./openFile";
import { answer, canCloseAll, dialog, error, rust, t, tauri, wait } from "./shellPort.testkit";

const { default: OfficeEditor } = await import("./OfficeEditor.vue");
const { default: SheetPane } = await import("./SheetPane.vue");

interface Shell {
  sel: { select(row: number, col: number): void };
  editor: { open(text: string): void; cancel(): void; draft: { value: string }; commit(way: string): Promise<unknown>; undoStack: { value: unknown[] }; readOnly: { value: boolean } };
}
interface Exposed {
  canClose(): Promise<boolean>;
  saveCopy(): Promise<string | null>;
  focus(): void;
}
type Editor = ReturnType<typeof editor>;

/** The plugin: which files are open under which id. A path that is open already gives the same id. */
function plugin() {
  const open = new Map<string, string>();
  const closed: string[] = [];
  let count = 0;
  let openPath = async (path: string): Promise<OfficeFile> => {
    if (path.includes("missing")) throw error("open_failed");
    if (!open.has(path)) open.set(path, `f${++count}`);
    const name = path.split("/").pop()!;
    return { id: open.get(path)!, name, folder: "Work", format: name.split(".").pop()!, readOnly: null };
  };
  const answers: Record<string, (args: Record<string, unknown>) => unknown> = {
    open_path: ({ path }) => openPath(path as string),
    close: ({ id }) => {
      closed.push(id as string);
      for (const [path, at] of open) if (at === id) open.delete(path);
    },
    locale: () => "vi-VN",
    has_password: () => false,
    tabs: () => ({ sheets: ["Jan", "Feb"].map((name) => ({ name, state: "visible", tabColor: null, chart: false })), activeTab: 0 }),
    notes: () => ({ comments: [], links: [] }),
  };
  /** Each file has cells and versions of its own. */
  const files = new Map<string, { state: ReturnType<typeof rust>; run: (cmd: string, args: object) => unknown }>();
  const fileOf = (id = "") => {
    const known = files.get(id);
    if (known) return known;
    const state = rust();
    const made = { state, run: tauri.invoke.getMockImplementation()! };
    files.set(id, made);
    tauri.invoke.mockImplementation(call);
    return made;
  };
  const call = async (cmd: string, args: Record<string, unknown> = {}) => {
    const name = cmd.replace("plugin:amba-office-tauri|", "");
    return Object.hasOwn(answers, name) ? answers[name](args) : fileOf(args.id as string).run(cmd, args);
  };
  tauri.invoke.mockImplementation(call);
  return { of: (id: string) => fileOf(id).state, closed, answers, slowly: (by: Promise<void>) => void (openPath = ((now) => async (path) => (await by, now(path)))(openPath)) };
}

function editor(props: Record<string, unknown>) {
  const w = mount(OfficeEditor, { props: { language: "en", ...props }, attachTo: document.body });
  const pane = () => w.findComponent(SheetPane);
  const shell = () => (pane().vm.$ as unknown as { setupState: { shell: Shell } }).setupState.shell;
  const states = () => (w.emitted("state") ?? []) as [OfficeState, OfficeStateDetails][];
  return { w, pane, shell, states, last: () => states()[states().length - 1], exposed: w.vm as unknown as Exposed };
}
/** Editors whose files are shown. */
async function shown(...all: Editor[]) {
  await vi.waitFor(() => all.forEach((e) => expect(e.pane().exists()).toBe(true)));
  await wait(60);
}
async function type(e: Editor, text: string) {
  e.shell().editor.open(text);
  await e.shell().editor.commit("down");
}
const calls = (name: string) => tauri.invoke.mock.calls.filter(([c]) => c === `plugin:amba-office-tauri|${name}`).map(([, args]) => args);

beforeEach(() => {
  const { ctx } = fakeContext();
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(() => ctx as never);
});
afterEach(async () => {
  await wait();
  vi.restoreAllMocks();
});
// The last hook runs first: the files are freed while their test still answers.
enableAutoUnmount(afterEach);

describe("one editor", () => {
  it("opens a path, says its state, and frees the file when it goes", async () => {
    const p = plugin();
    const e = editor({ path: "/a/Budget.xlsx" });
    expect(e.last()).toEqual(["opening", { file: null, text: "", warn: false, unread: true, password: false }]);
    await shown(e);
    expect(e.last()[0]).toBe("saved");
    expect(e.last()[1]).toMatchObject({ file: { id: "f1", name: "Budget.xlsx", format: "xlsx" }, text: t("saved"), warn: false });
    await type(e, "7");
    expect(p.of("f1").writes).toEqual(["0,0=7"]);
    e.w.unmount();
    await wait();
    expect(p.closed).toEqual(["f1"]);
  });

  it("takes a file the app has opened, and opens it no second time", async () => {
    plugin();
    const e = editor({ file: { id: "own", name: "Own.xlsx", folder: "Work", format: "xlsx", readOnly: null } });
    await shown(e);
    expect(calls("open_path")).toEqual([]);
    expect(e.last()[1].file?.id).toBe("own");
  });

  it("says why a file does not open, in the person's words", async () => {
    plugin();
    vi.spyOn(console, "error").mockImplementation(() => {});
    const e = editor({ path: "/a/missing.xlsx" });
    await vi.waitFor(() => expect(e.w.emitted("error")).toHaveLength(1));
    const [[{ code, message }]] = e.w.emitted("error") as [[{ code: string; message: string }]];
    expect(code).toBe("open_failed");
    expect(e.w.find(".pane-state").text()).toBe(message);
    expect(e.last()[0]).toBe("unread");
  });

  it("frees a file that is opened only after the editor is gone", async () => {
    const p = plugin();
    let go = () => {};
    p.slowly(new Promise((done) => (go = done)));
    const e = editor({ path: "/a/Budget.xlsx" });
    await vi.waitFor(() => expect(calls("open_path")).toHaveLength(1));
    e.w.unmount();
    go();
    await vi.waitFor(() => expect(p.closed).toEqual(["f1"]));
  });

  it("goes on to another path, and stays while something is not saved", async () => {
    const p = plugin();
    const e = editor({ path: "/a/One.xlsx" });
    await shown(e);
    await e.w.setProps({ path: "/a/Two.xlsx" });
    await vi.waitFor(() => expect(e.last()[1].file?.name).toBe("Two.xlsx"));
    await shown(e);
    expect(p.closed).toEqual(["f1"]);
    p.of("f2").write = async () => Promise.reject(error("write"));
    vi.spyOn(console, "error").mockImplementation(() => {});
    e.shell().editor.open("lost?");
    await e.w.setProps({ path: "/a/Three.xlsx" });
    await wait(100);
    expect([e.last()[1].file?.name, e.w.find("[data-testid='office-notice']").text()]).toEqual(["Two.xlsx", expect.stringContaining(t("stays_open", { name: "Two.xlsx" }))]);
    expect(e.w.emitted("attention")).toHaveLength(1);
    expect(p.closed).toEqual(["f1"]);
  });

  describe("carries out what had to wait", () => {
    /** An editor with a text in a cell that the file refuses. */
    async function refused(rule: object | null = null) {
      const p = plugin();
      p.of("f1").rule = rule;
      const e = editor({ path: "/a/One.xlsx" });
      await shown(e);
      const refuse = () => void (p.of("f1").write = async () => Promise.reject(error("write")));
      refuse();
      vi.spyOn(console, "error").mockImplementation(() => {});
      e.shell().editor.open("lost?");
      return {
        p, e, refuse,
        asks: async (props: object) => (await e.w.setProps(props), await wait(100)),
        save: async () => ((p.of("f1").write = async () => {}), await e.shell().editor.commit("down"), await wait(100)),
        // Each once: an id that an earlier test has freed is asked for again.
        opened: () => [...new Set(calls("open_path").map((a) => (a as { path: string }).path.slice(3, -5)))],
        now: () => [e.last()[1].file?.name, e.last()[0]],
      };
    }

    it("another file with `readOnly`, once the text is saved", async () => {
      const { p, e, asks, save, now } = await refused();
      await asks({ path: "/a/Two.xlsx", readOnly: true });
      expect(now()).toEqual(["One.xlsx", "not-saved"]);
      await save();
      await vi.waitFor(() => expect(now()).toEqual(["Two.xlsx", "read-only"]));
      expect([p.of("f1").writes, p.closed]).toEqual([["0,0=lost?"], ["f1"]]);
      expect(e.w.emitted("attention")).toHaveLength(1);
    });

    it.each([
      ["readOnly", (e: Editor) => e.last()[0] === "read-only"],
      ["viewer", (e: Editor) => !e.w.find("[data-testid='office-tool-tabs']").exists() && !e.w.find("[data-tool-tab]").exists()],
    ])("`%s`", async (prop, done) => {
      const { p, e, asks, save } = await refused();
      await asks({ [prop]: true });
      expect(done(e)).toBe(false);
      await save();
      await vi.waitFor(() => expect(done(e)).toBe(true));
      expect(p.of("f1").writes).toEqual(["0,0=lost?"]);
    });

    it("once the text is given up", async () => {
      const { e, p, asks, now } = await refused();
      await asks({ path: "/a/Two.xlsx" });
      e.shell().editor.cancel();
      await vi.waitFor(() => expect(now()[0]).toBe("Two.xlsx"));
      expect(p.of("f1").writes).toEqual([]);
    });

    it("the newest wish only", async () => {
      const { asks, save, now, opened } = await refused();
      await asks({ path: "/a/Two.xlsx" });
      await asks({ path: "/a/Three.xlsx" });
      await save();
      await vi.waitFor(() => expect(now()).toEqual(["Three.xlsx", "saved"]));
      expect(opened()).toEqual(["One", "Three"]);
    });

    it("nothing that was taken back", async () => {
      const { p, asks, save, now, opened } = await refused();
      await asks({ path: "/a/Two.xlsx", readOnly: true, viewer: true });
      await asks({ path: "/a/One.xlsx", readOnly: false, viewer: undefined });
      await save();
      expect([now(), opened(), p.closed]).toEqual([["One.xlsx", "saved"], ["One"], []]);
    });

    it("the lock of the file that stays when only the other file is taken back", async () => {
      const { asks, save, now } = await refused();
      await asks({ path: "/a/Two.xlsx", readOnly: true });
      await asks({ path: "/a/One.xlsx" });
      expect(now()).toEqual(["One.xlsx", "not-saved"]);
      await save();
      expect(now()).toEqual(["One.xlsx", "read-only"]);
    });

    it("once a text that its cell does not allow is changed", async () => {
      const { p, e, asks, now } = await refused({ items: ["Red"], values: ["Red"], truncated: true, allowBlank: true, showErrorMessage: true, errorStyle: "warning", errorTitle: null, error: "Pick a colour" });
      p.of("f1").write = async () => {};
      await asks({ path: "/a/Two.xlsx" });
      await vi.waitFor(() => expect(dialog()).not.toBeNull());
      await answer("no");
      await wait(100);
      expect([now()[0], p.of("f1").writes]).toEqual(["One.xlsx", []]);
      e.shell().editor.draft.value = "Red";
      await e.shell().editor.commit("down");
      await vi.waitFor(() => expect(now()[0]).toBe("Two.xlsx"));
      expect(p.of("f1").writes).toEqual(["0,0=Red"]);
    });

    it("not while the text is refused again", async () => {
      const { e, refuse, asks, save, now } = await refused();
      await asks({ path: "/a/Two.xlsx" });
      refuse();
      await e.shell().editor.commit("down");
      await wait(100);
      expect(now()).toEqual(["One.xlsx", "not-saved"]);
      await save();
      await vi.waitFor(() => expect(now()[0]).toBe("Two.xlsx"));
    });
  });

  it("is only shown with `read-only`, and can be changed again without it", async () => {
    plugin();
    const e = editor({ path: "/a/Budget.xlsx", readOnly: true });
    await shown(e);
    expect(e.last()).toEqual(["read-only", expect.objectContaining({ text: t("read_only"), tip: t("read_only_app_tip") })]);
    expect(e.shell().editor.readOnly.value).toBe(true);
    await e.w.setProps({ readOnly: false });
    expect([e.last()[0], e.shell().editor.readOnly.value]).toEqual(["saved", false]);
  });

  it("writes numbers as the plugin says, or as the app does", async () => {
    plugin();
    const [a, b] = [editor({ path: "/a/One.xlsx" }), editor({ path: "/a/Two.xlsx", locale: "en-US" })];
    await shown(a, b);
    const signs = (e: Editor) => (e.pane().props("office") as { locale: { value: { numbers: { decimal: string } } } }).locale.value.numbers.decimal;
    expect([signs(a), signs(b)]).toEqual([",", "."]);
    expect(calls("locale")).toHaveLength(1);
  });

  it("follows the disk: changed, gone, and there again", async () => {
    plugin();
    const e = editor({ path: "/a/Budget.xlsx" });
    await shown(e);
    tauri.heard.get("amba-office://file-gone")!({ payload: { id: "f1" } });
    await nextTick();
    expect(e.last()).toEqual(["gone", expect.objectContaining({ text: t("file_missing"), warn: true })]);
    tauri.heard.get("amba-office://file-changed")!({ payload: { id: "f1", fileVersion: "v5" } });
    await nextTick();
    expect([e.last()[0], e.w.find("[data-testid='office-notice'] span").text()]).toEqual(["saved", t("file_changed", { name: "Budget.xlsx" })]);
    await e.w.find("[data-testid='office-notice-close']").trigger("click");
    expect(e.w.find("[data-testid='office-notice']").exists()).toBe(false);
  });

  it("changes the toolbar as the app says, also while the file is open", async () => {
    plugin();
    const run = vi.fn();
    const share = { tab: "end", control: { kind: "button" as const, id: "share", icon: "mdi:link", label: "Share" }, run };
    const e = editor({ path: "/a/Budget.xlsx", toolbar: { sheet: { hide: ["find"], add: [share] }, word: { hide: ["zoom"] } } });
    await shown(e);
    const has = (...ids: string[]) => ids.map((id) => e.w.find(`[data-testid='${id}']`).exists());
    expect(has("studio-find", "fb-share", "canvas-zoom")).toEqual([false, true, true]);
    await e.w.find("[data-testid='fb-share']").trigger("click");
    expect(run).toHaveBeenCalledOnce();
    const pane = e.pane().element;
    await e.w.setProps({ toolbar: { sheet: { hide: ["zoom"] } } });
    expect(has("studio-find", "fb-share", "canvas-zoom")).toEqual([true, false, false]);
    await e.w.setProps({ toolbar: undefined });
    expect(has("studio-find", "fb-share", "canvas-zoom")).toEqual([true, false, true]);
    expect(e.pane().element).toBe(pane);
  });

  it("shows the app's words in place of ours", async () => {
    plugin();
    const e = editor({ path: "/a/Budget.xlsx", text: { editor: { saved: "Safe" } } });
    await shown(e);
    expect(e.last()[1].text).toBe("Safe");
  });
});

describe("what the app does itself", () => {
  const copy = { id: "c1", name: "Copy.xlsx", folder: "Work", format: "xlsx", readOnly: null };

  it("lets a copy go that nobody shows, and gives it to an app that does", async () => {
    const p = plugin();
    p.answers.save_copy = () => copy;
    const app: OfficeApp = { openCopy: vi.fn(), notice: vi.fn() };
    const [plain, own] = [editor({ path: "/a/One.xlsx" }), editor({ path: "/a/Two.xlsx", app })];
    await shown(plain, own);
    expect(await plain.exposed.saveCopy()).toBe("Copy.xlsx");
    expect([p.closed, plain.w.find("[data-testid='office-notice'] span").text()]).toEqual([["c1"], t("copy_saved", { name: "Copy.xlsx" })]);
    expect(await own.exposed.saveCopy()).toBe("Copy.xlsx");
    expect(app.openCopy).toHaveBeenCalledWith(copy, undefined);
    expect(app.notice).toHaveBeenCalledWith({ text: t("copy_saved", { name: "Copy.xlsx" }), warn: false, tip: undefined });
    expect([p.closed, own.w.find("[data-testid='office-notice']").exists()]).toEqual([["c1"], false]);
  });

  it("asks with the package's dialog, or with the app's", async () => {
    const p = plugin();
    p.answers.copy_as_xlsx = ({ unprotected }) => {
      if (!unprotected) throw error("crypto_copy_unprotected");
      return { file: copy, macrosDropped: false };
    };
    const confirm = vi.fn(async () => false);
    const app = { questions: { confirm, range: vi.fn(), rangeWithCheck: vi.fn() } };
    const [plain, own] = [editor({ path: "/a/One.xls" }), editor({ path: "/a/Two.xls", app })];
    await shown(plain, own);
    const copyOf = (e: Editor) => (e.pane().props("office") as { copyAsXlsx(): Promise<void> }).copyAsXlsx();
    const done = copyOf(plain);
    await vi.waitFor(() => expect(dialog()).not.toBeNull());
    await answer("cancel");
    await done;
    await copyOf(own);
    expect([confirm.mock.calls.length, dialog(), p.closed]).toEqual([1, null, []]);
  });
});

describe("two editors on one page", () => {
  it("have nothing in common: files, notices, undo steps, languages", async () => {
    const p = plugin();
    const [a, b] = [editor({ path: "/a/One.xlsx" }), editor({ path: "/a/Two.xlsx", text: { editor: { saved: "Safe" } } })];
    await shown(a, b);
    await type(a, "7");
    expect([a.shell().editor.undoStack.value.length, b.shell().editor.undoStack.value.length]).toEqual([1, 0]);
    tauri.heard.get("amba-office://file-gone")!({ payload: { id: "f1" } });
    await nextTick();
    expect([a.last()[0], b.last()[0], b.last()[1].text]).toEqual(["gone", "saved", "Safe"]);
    expect(b.w.find("[data-testid='office-notice']").exists()).toBe(false);
    a.w.unmount();
    await wait();
    expect(p.closed).toEqual(["f1"]);
    await type(b, "8");
    expect(b.shell().editor.undoStack.value).toHaveLength(1);
  });

  it("show the same file: a change in one is read by the other, and the file is freed with the last", async () => {
    const p = plugin();
    const [a, b] = [editor({ path: "/a/One.xlsx" }), editor({ path: "/a/One.xlsx" })];
    await shown(a, b);
    await type(b, "1");
    await wait(60);
    const outside = (e: Editor) => (e.pane().props("office") as { file: { outside?: string } }).file.outside;
    expect([outside(a), outside(b)]).toEqual([`v${p.of("f1").version}`, undefined]);
    // Undo in one must not take back what the other has written since.
    await type(a, "2");
    await wait(60);
    expect([a.shell().editor.undoStack.value.length, b.shell().editor.undoStack.value.length]).toEqual([1, 0]);
    expect(p.of("f1").writes).toEqual(["0,0=1", "0,0=2"]);
    expect([a, b].map((e) => e.w.find("[data-testid='office-notice']").exists())).toEqual([false, false]);
    a.w.unmount();
    await wait();
    expect(p.closed).toEqual([]);
    await type(b, "3");
    expect(p.of("f1").writes).toHaveLength(3);
    b.w.unmount();
    await wait();
    expect(p.closed).toEqual(["f1"]);
  });

  it("opens a file again that is just being freed", async () => {
    const p = plugin();
    let go = () => {};
    const closing = p.answers.close;
    p.answers.close = async (args) => {
      await new Promise<void>((done) => (go = done));
      closing(args);
    };
    const a = editor({ path: "/a/One.xlsx" });
    await shown(a);
    a.w.unmount();
    await wait();
    const b = editor({ path: "/a/One.xlsx" });
    await wait();
    go();
    await shown(b);
    expect([p.closed, b.last()[1].file?.id]).toEqual([["f1"], "f2"]);
    p.answers.close = closing;
  });

  it("loses nothing when the plugin does not free a file: it opens again, and the person hears nothing", async () => {
    const p = plugin();
    p.answers.close = () => {
      throw error("internal");
    };
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    const a = editor({ path: "/a/One.xlsx" });
    await shown(a);
    await type(a, "7");
    await a.w.setProps({ path: "/a/Two.xlsx" });
    await vi.waitFor(() => expect(a.last()[1].file?.name).toBe("Two.xlsx"));
    await shown(a);
    expect([p.of("f1").writes, warn.mock.calls.filter(([text]) => text === "A file could not be closed:")]).toEqual([["0,0=7"], [[expect.anything(), error("internal")]]]);
    expect([a.w.emitted("error"), a.w.emitted("attention"), a.w.find("[data-testid='office-notice']").exists()]).toEqual([undefined, undefined, false]);
    const b = editor({ path: "/a/One.xlsx" });
    await shown(b);
    await type(b, "8");
    expect([b.last()[1].file?.id, p.of("f1").writes]).toEqual(["f1", ["0,0=7", "0,0=8"]]);
  });

  it("keeps the place, the text and the undo steps of the one that is not in front", async () => {
    plugin();
    const page = reactive({ front: "One" });
    const w = mount(defineComponent(() => () => ["One", "Two"].map((n) => h(OfficeEditor, { key: n, path: `/a/${n}.xlsx`, language: "en", shown: page.front === n }))), { attachTo: document.body });
    await vi.waitFor(() => expect(w.findAllComponents(SheetPane)).toHaveLength(2));
    await wait(60);
    const [one, two] = w.findAll("[data-testid='studio-pane']");
    const paneOne = w.findAllComponents(SheetPane)[0].element;
    page.front = "Two";
    await flushPromises();
    expect([one.classes("away"), one.attributes("inert") !== undefined, two.classes("away")]).toEqual([true, true, false]);
    page.front = "One";
    await flushPromises();
    expect(w.findAllComponents(SheetPane)[0].element).toBe(paneOne);
  });

  it("are all asked before the page closes; the first that cannot says why", async () => {
    const p = plugin();
    const [a, b] = [editor({ path: "/a/One.xlsx" }), editor({ path: "/a/Two.xlsx" })];
    await shown(a, b);
    expect(await canCloseAll()).toBe(true);
    vi.spyOn(console, "error").mockImplementation(() => {});
    p.of("f2").write = async () => Promise.reject(error("write"));
    b.shell().editor.open("lost?");
    expect([await canCloseAll(), await a.exposed.canClose()]).toEqual([false, true]);
    expect([a.w.emitted("attention"), b.w.emitted("attention")]).toEqual([undefined, [[]]]);
    p.of("f2").write = async () => {};
    await b.shell().editor.commit("down");
    expect(await b.exposed.canClose()).toBe(true);
    expect(p.of("f2").writes).toEqual(["0,0=lost?"]);
  });
});
