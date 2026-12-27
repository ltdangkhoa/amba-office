// @vitest-environment jsdom
import { mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, describe, expect, it } from "vitest";
import { defineComponent, h, nextTick } from "vue";
import { activeId, closeFile, error, file, files, notice, onFinish, saveCopy, start, t, tauri, wait } from "./shellPort.testkit";

// After the testkit, whose mocks it needs.
const { useDocumentClosing } = await import("./documentClosing");

let w: VueWrapper | null = null;
afterEach(() => {
  w?.unmount();
  w = null;
});

const NAME = "Plan.docx";

/**
 * A document in a pane, with an editor that ends as the package's do: `typed` waits for its write,
 * a refused text is kept and owed again, or, with `letsGo`, handed to the host once.
 */
async function open({ letsGo = false } = {}) {
  const state = {
    text: "",
    typed: null as string | null,
    comment: "",
    write: async () => {},
    /** Work of the editor before it writes. */
    before: async () => {},
    /** Runs while the last writes are under way. */
    during: () => {},
    edit: (_: string): Promise<unknown> => Promise.resolve(),
  };
  tauri.invoke.mockResolvedValue(undefined);
  files.push(file({ name: NAME, format: "docx" }));
  const shown = files[files.length - 1];
  activeId.value = shown.id;
  let leaving: Promise<void> | null = null;
  const Pane = defineComponent({
    setup() {
      const { closing, watchWrites } = useDocumentClosing(shown, { keepsRefused: !letsGo, waits: () => state.comment || null });
      const host = watchWrites({
        async edit(text: string) {
          await state.write();
          state.text = text;
        },
      });
      state.edit = host.edit;
      const finish = (window: boolean) => {
        if (leaving) return leaving;
        if (state.typed === null) return null;
        let refused: string | null = null;
        const run = async () => {
          await state.before();
          const text = state.typed!;
          state.during();
          try {
            await host.edit(text);
            if (state.typed === text) state.typed = null;
          } catch {
            refused = text;
            if (letsGo) state.typed = null;
          }
        };
        return (leaving = closing.lastWrites({ run, owed: () => (refused ? { place: "p", text: refused } : null) }, window).then(() => void (leaving = null)));
      };
      closing.typedBy({ finish: () => finish(false), leaving: () => leaving });
      closing.onWindowClose(() => finish(true));
      return () => h("p");
    },
  });
  // The pane goes with its file, as in the window.
  w = mount(defineComponent({ setup: () => () => files.filter((f) => f.id === shown.id).map((f) => h(Pane, { key: f.id })) }));
  await nextTick();
  return { state, shown };
}

const asked = (name: string) => tauri.invoke.mock.calls.filter(([c]) => c === name).map(([, a]) => a);
const fail = (code = "write", kind = "failed") => async () => {
  throw error(code, kind);
};
/** Asks the window to close; its answer. */
async function closeWindow(): Promise<boolean> {
  tauri.invoke.mockImplementation(async (c: string) => (c === "studio_startup" ? { opened: { files: [], failed: [] }, language: "en" } : undefined));
  await start();
  tauri.heard.get("studio-closing")!({ payload: null });
  while (!asked("studio_close_ready").length) await wait(20);
  return (asked("studio_close_ready")[0] as { ready: boolean }).ready;
}
const STAYS = () => t("stays_open", { name: NAME });

describe("closing a document", () => {
  it("writes what is typed first, and closes", async () => {
    const { state } = await open();
    state.typed = "Last words";
    await closeFile("f1");
    expect([state.text, files.length, asked("plugin:amba-office|close")]).toEqual(["Last words", 0, [{ id: "f1" }]]);
  });

  it("writes what is typed during the last write, too", async () => {
    const { state } = await open();
    state.typed = "One";
    state.during = () => {
      state.during = () => {};
      void Promise.resolve().then(() => (state.typed = "One and two"));
    };
    await closeFile("f1");
    expect([state.text, files.length]).toEqual(["One and two", 0]);
  });

  it("stays open while the file refuses the text, and closes once it takes it or the person drops it", async () => {
    const { state, shown } = await open();
    state.typed = "Precious";
    state.write = fail("busy", "busy");
    for (let i = 0; i < 2; i++) {
      await closeFile("f1");
      expect([files.length, state.typed, notice.value]).toEqual([1, "Precious", { text: STAYS(), warn: true }]);
    }
    expect([shown.unsaved, asked("plugin:amba-office|close")]).toEqual([true, []]);
    state.write = async () => {};
    await closeFile("f1");
    expect([state.text, files.length]).toEqual(["Precious", 0]);
  });

  it("shows a text that its editor has let go", async () => {
    const { state } = await open({ letsGo: true });
    state.typed = "Precious";
    state.write = fail();
    await closeFile("f1");
    expect(files).toHaveLength(1);
    expect(notice.value).toEqual({ text: `${STAYS()}\n${t("text_dropped", { value: "Precious", place: NAME })}`, warn: true });
    await closeFile("f1");
    expect(files).toEqual([]);
  });

  it("stays open when a text could not be emptied, which nobody can owe", async () => {
    const { state } = await open({ letsGo: true });
    state.typed = "";
    state.write = fail();
    await closeFile("f1");
    expect([files.length, notice.value?.text]).toEqual([1, STAYS()]);
  });

  it("waits for a change that is no text, and stays open when it fails", async () => {
    const { state } = await open();
    let end = () => {};
    state.write = () => new Promise<void>((_, refuse) => (end = () => refuse(error("write"))));
    const format = state.edit("bold").catch(() => {});
    const closed = closeFile("f1");
    await wait(80);
    expect(asked("plugin:amba-office|close")).toEqual([]);
    end();
    await Promise.all([format, closed]);
    expect([files.length, notice.value?.text]).toEqual([1, STAYS()]);
  });

  it("takes the answer that the file has the text already for no failure", async () => {
    const { state, shown } = await open();
    state.write = async () => {
      throw { ...error("noChange", "refused"), reason: "noChange" };
    };
    await state.edit("same").catch(() => {});
    expect(shown.unsaved).toBe(false);
  });

  it("stays open for a comment that is not sent, of which a copy is saved all the same", async () => {
    const { state } = await open();
    state.comment = "Why?";
    await closeFile("f1");
    expect([files.length, notice.value]).toEqual([1, { text: t("comment_waits", { name: NAME, value: "Why?" }), warn: true }]);
    await saveCopy("f1");
    expect(asked("plugin:amba-office|save_copy")).toHaveLength(1);
    state.comment = "";
    await closeFile("f1");
    expect(files).toEqual([]);
  });

  it("writes what is typed before a copy is saved, and saves none without it", async () => {
    const { state } = await open();
    state.typed = "In the copy";
    state.write = fail();
    await saveCopy("f1");
    expect(asked("plugin:amba-office|save_copy")).toEqual([]);
    state.write = async () => {};
    await saveCopy("f1");
    expect([state.text, asked("plugin:amba-office|save_copy").length]).toEqual(["In the copy", 1]);
  });
});

describe("closing the window over a document", () => {
  it("waits for a slow write", async () => {
    const { state } = await open();
    state.typed = "Slow";
    state.write = () => wait(2300) as Promise<void>;
    expect(await closeWindow()).toBe(true);
    expect(state.text).toBe("Slow");
  }, 10_000);

  it("stays open for text that is left, for a comment that waits, and for a sheet after it", async () => {
    const { state } = await open();
    state.typed = "Kept";
    state.write = fail("busy", "busy");
    expect(await closeWindow()).toBe(false);
    expect([state.typed, notice.value?.text]).toEqual(["Kept", STAYS()]);

    tauri.invoke.mockClear();
    [state.typed, state.comment] = [null, "Why?"];
    expect(await closeWindow()).toBe(false);

    tauri.invoke.mockClear();
    state.comment = "";
    files.push(file({ id: "f2" }));
    const release = onFinish("f2", async () => false);
    expect(await closeWindow()).toBe(false);
    expect(activeId.value).toBe("f2");
    release();
  });

  it("stays open, before the app takes the page for a stuck one, when the editor hangs; a text it lets go later is shown", async () => {
    const { state } = await open({ letsGo: true });
    let go = () => {};
    state.typed = "First";
    state.before = () => new Promise<void>((done) => (go = done));
    state.write = fail();
    const from = performance.now();
    expect(await closeWindow()).toBe(false);
    expect(performance.now() - from).toBeLessThan(2800);
    go();
    await wait();
    expect(notice.value?.text).toBe(t("text_dropped", { value: "First", place: NAME }));
  }, 10_000);
});
