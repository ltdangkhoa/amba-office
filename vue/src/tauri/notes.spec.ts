// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import { nextTick } from "vue";
import { author } from "./author";
import { chooseLanguage, error, file, open, rust, sheetT, t, wait } from "./shellPort.testkit";

const NOTE = { place: "Jan!A1", row: 0, col: 0, author: "Ann", text: "why?", at: null, byAgent: false, done: false, replies: [] };
const WEB = { row: 1, col: 0, lastRow: 1, lastCol: 0, url: "https://example.com/a", location: null, tooltip: null };
const PLACE = { row: 2, col: 0, lastRow: 2, lastCol: 0, url: null, location: "Feb!B2", tooltip: null };

async function sheet(over = {}, opened: () => Promise<unknown> = async () => {}) {
  const sent: object[] = [];
  const links: string[] = [];
  const state = rust((cmd, args) => {
    if (cmd === "plugin:amba-office|notes") return Promise.resolve({ comments: [NOTE], links: [WEB, PLACE] });
    if (cmd === "plugin:amba-office|open_link") return links.push((args as { address: string }).address), opened();
    if (cmd !== "plugin:amba-office|edit_note") return undefined;
    sent.push(args);
    return Promise.resolve({ fileVersion: `v${++state.version}`, revisionId: `r${sent.length}`, recalculated: 0 });
  });
  const e = await open(file(over));
  const follow = (row: number) => e.tools.click!(new MouseEvent("click", { metaKey: true }), { row, col: 0 });
  return { ...e, sent, links, follow };
}

afterEach(() => (author.value = ""));

describe("notes and links of cells", () => {
  it("are signed with the name the person gave, or a neutral one", async () => {
    const e = await sheet();
    e.shell.sel.select(4, 1);
    e.cells.openComment();
    await e.cells.saveComment("new");
    expect(e.sent[0]).toEqual({ id: "f1", sheet: "Jan", at: { row: 4, col: 1 }, edit: { kind: "setComment", text: "new" }, author: "Studio user", base: "v1" });
    expect(e.shell.editor.undoStack.value).toHaveLength(1);
    await wait();
    author.value = " Bob ";
    e.shell.sel.select(0, 0);
    e.cells.openComment();
    expect(e.cells.dialog.value).toMatchObject({ kind: "comment", exists: true, text: "why?" });
    await e.cells.sendReply("so");
    expect(e.sent[1]).toMatchObject({ edit: { kind: "reply", text: "so" }, author: "Bob", base: "v2" });
    author.value = "";
    chooseLanguage("vi");
    await nextTick();
    await wait();
    e.cells.openComment();
    await e.cells.sendReply("vì thế");
    expect(e.sent[2]).toMatchObject({ author: t("author_default") });
  });

  it("⌘K opens the box of a link, and an address it does not take writes nothing", async () => {
    const e = await sheet();
    e.shell.sel.select(5, 0);
    e.grid.dispatchEvent(new KeyboardEvent("keydown", { key: "k", metaKey: true, bubbles: true, cancelable: true }));
    expect(e.cells.dialog.value).toMatchObject({ kind: "link", row: 5 });
    expect(await e.cells.saveLink("file:///etc/hosts")).toBe(false);
    expect(e.sent).toEqual([]);
    expect(await e.cells.saveLink("https://example.com/b")).toBe(true);
    expect(e.sent[0]).toMatchObject({ edit: { kind: "setLink", url: "https://example.com/b" } });
  });

  it("⌘-click follows a link: an address through the Rust side, which says what it does not open, a place in the grid", async () => {
    const e = await sheet({}, () => Promise.reject(error("link_address", "invalid")));
    expect(e.tools.pointer!.hasLink!(1, 0)).toBe(true);
    expect(e.follow(4)).toBe(false);
    expect(e.follow(1)).toBe(true);
    await wait();
    expect(e.links).toEqual(["https://example.com/a"]);
    expect(e.shell.notice.value).toBe(t("error_link_address"));
    expect(e.follow(2)).toBe(true);
    await wait();
    expect(e.shell.currentSheet.value?.name).toBe("Feb");
  });

  it("say why an .xls takes none, and are not read of a text file", async () => {
    const e = await sheet({ format: "xls", name: "a.xls" });
    for (const [id, why] of [["comment", "binary_off_note"], ["link", "binary_off_link"]] as const) {
      expect(e.tools.menuItems!().find((i) => i.id === id), id).toMatchObject({ disabled: true, hint: sheetT(why, { ext: ".xls" }) });
    }
    expect(e.cells.notes.value?.comments ?? []).toEqual([]);
  });
});
