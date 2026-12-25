// The note / link box over a fake dialog: the thread with the host's agent badge, Resolve and
// Reopen (a resolved note is collapsed with no reply field), the keys (⌘Enter saves or replies,
// Enter saves a link, Esc cancels), Delete / Remove, and vi strings.
import { afterEach, describe, expect, it } from "vitest";
import { defineComponent, h, nextTick } from "vue";
import { mount, type VueWrapper } from "@vue/test-utils";
import { provideOfficeI18n } from "../i18n";
import NoteDialog from "./NoteDialog.vue";
import type { NoteDialogState, NoteThread } from "./notes";

let w: VueWrapper | null = null;
afterEach(() => {
  w?.unmount();
  w = null;
});

const reply = { author: "Bot · Accounts", text: "Matches", byAgent: true };
const note = (done: boolean): NoteThread => ({ author: "Owner", text: "Check", byAgent: false, done, replies: [reply] });
const comment = (done: boolean, exists = true): NoteDialogState => ({ kind: "comment", text: "Check", exists, note: exists ? note(done) : null });
const open = (dialog: NoteDialogState, extra: Record<string, unknown> = {}) => {
  w = mount(NoteDialog, { props: { dialog, cell: "B2", ...extra }, attachTo: document.body });
  return w;
};
const tid = (id: string) => `[data-testid='${id}']`;

describe("NoteDialog", () => {
  it("an open note offers Resolve, the thread and a reply field", async () => {
    open(comment(false));
    expect(w!.find(tid("canvas-note-done")).exists()).toBe(false);
    expect(w!.findAll(tid("canvas-note-thread-entry"))).toHaveLength(2);
    expect(w!.find(tid("canvas-note-reply")).exists()).toBe(true);
    await w!.get(tid("canvas-note-resolve")).trigger("click");
    expect(w!.emitted("resolve")).toEqual([[true]]);
  });

  it("a resolved note is collapsed, has no reply field and reopens", async () => {
    open(comment(true));
    expect(w!.find(tid("canvas-note-done")).text()).toBe("Resolved");
    expect(w!.get(tid("canvas-note-thread")).classes()).toContain("muted");
    expect(w!.findAll(tid("canvas-note-thread-entry"))).toHaveLength(1);
    expect(w!.find(tid("canvas-note-reply")).exists()).toBe(false);
    expect(w!.get(tid("canvas-note-expand")).text()).toBe("1 replies");
    await w!.get(tid("canvas-note-expand")).trigger("click");
    expect(w!.findAll(tid("canvas-note-thread-entry"))).toHaveLength(2);
    expect(w!.get(tid("canvas-note-expand")).text()).toBe("Hide replies");
    await w!.get(tid("canvas-note-resolve")).trigger("click");
    expect(w!.emitted("resolve")).toEqual([[false]]);
  });

  it("the Resolve button is never off; its [?] tip explains resolving", () => {
    open(comment(false));
    expect((w!.get(tid("canvas-note-resolve")).element as HTMLButtonElement).disabled).toBe(false);
    expect(w!.find(tid("canvas-note-resolve-help")).exists()).toBe(true);
  });

  it("badges an agent's entries with the host's name, or 'Agent' by default", async () => {
    open(comment(false));
    const agent = () => w!.findAll(tid("canvas-note-thread-entry")).filter((e) => e.attributes("data-agent") === "true");
    expect(agent()).toHaveLength(1);
    expect(agent()[0].get(".canvas-note-agent").text()).toBe("Agent");
    await w!.setProps({ agentBadge: "Helper" });
    expect(agent()[0].get(".canvas-note-agent").text()).toBe("Helper");
  });

  it("names the cell, focuses the text and saves with ⌘Enter; Esc cancels and keys stay inside", async () => {
    const outer: string[] = [];
    document.body.addEventListener("keydown", (e) => outer.push(e.key));
    open(comment(false, false));
    await nextTick();
    await nextTick();
    const box = w!.get(tid("canvas-note-dialog"));
    expect(box.attributes("aria-label")).toBe("Comment on B2");
    expect(box.attributes("data-kind")).toBe("comment");
    expect(document.activeElement).toBe(w!.get(tid("canvas-note-text")).element);
    expect(w!.find(tid("canvas-note-delete")).exists()).toBe(false);
    expect(w!.find(tid("canvas-note-thread")).exists()).toBe(false);
    await w!.get(tid("canvas-note-text")).setValue("New note");
    await w!.get(tid("canvas-note-text")).trigger("keydown", { key: "Enter" });
    expect(w!.emitted("save-comment")).toBeUndefined();
    await w!.get(tid("canvas-note-text")).trigger("keydown", { key: "Enter", metaKey: true });
    expect(w!.emitted("save-comment")).toEqual([["New note"]]);
    await box.trigger("keydown", { key: "Escape" });
    expect(w!.emitted("cancel")).toHaveLength(1);
    expect(outer).toEqual([]);
  });

  it("replies with the button or Ctrl+Enter in the reply field; Delete deletes", async () => {
    open(comment(false));
    const send = w!.get(tid("canvas-note-reply-send"));
    expect((send.element as HTMLButtonElement).disabled).toBe(true);
    await w!.get(tid("canvas-note-reply")).setValue("Thanks");
    expect((send.element as HTMLButtonElement).disabled).toBe(false);
    await send.trigger("click");
    await w!.get(tid("canvas-note-reply")).trigger("keydown", { key: "Enter", ctrlKey: true });
    expect(w!.emitted("reply")).toEqual([["Thanks"], ["Thanks"]]);
    expect(w!.emitted("save-comment")).toBeUndefined();
    await w!.get(tid("canvas-note-delete")).trigger("click");
    expect(w!.emitted("delete-comment")).toHaveLength(1);
    await w!.get(tid("canvas-note-save")).trigger("click");
    expect(w!.emitted("save-comment")).toEqual([["Check"]]);
  });

  it("tells every input; another dialog starts the fields anew, with what waits for it", async () => {
    open(comment(false, false));
    await w!.get(tid("canvas-note-text")).setValue("For B2");
    expect(w!.emitted("typing")!.at(-1)).toEqual([{ text: "For B2", reply: "", address: "" }]);
    // Another prop is no new box.
    await w!.setProps({ agentBadge: "Helper" });
    expect((w!.get(tid("canvas-note-text")).element as HTMLTextAreaElement).value).toBe("For B2");
    await w!.setProps({ dialog: { ...comment(true), typed: { reply: "Later" } }, cell: "B5" });
    expect((w!.get(tid("canvas-note-text")).element as HTMLTextAreaElement).value).toBe("Check");
    // A resolved note keeps a typed reply, which is sent once it is reopened.
    expect((w!.get(tid("canvas-note-reply")).element as HTMLTextAreaElement).value).toBe("Later");
    expect((w!.get(tid("canvas-note-reply-send")).element as HTMLButtonElement).disabled).toBe(true);
    await w!.get(tid("canvas-note-reply")).trigger("keydown", { key: "Enter", ctrlKey: true });
    expect(w!.emitted("reply")).toBeUndefined();
  });

  it("a link saves with Enter (not while composing) and an existing one can be removed", async () => {
    open({ kind: "link", address: "https://example.com", exists: true });
    const field = w!.get(tid("canvas-link-address"));
    expect(w!.get(tid("canvas-note-dialog")).attributes("aria-label")).toBe("Link on B2");
    await field.setValue("Sheet2!A1");
    await field.trigger("keydown", { key: "Enter", isComposing: true });
    expect(w!.emitted("save-link")).toBeUndefined();
    await field.trigger("keydown", { key: "Enter" });
    expect(w!.emitted("save-link")).toEqual([["Sheet2!A1"]]);
    await w!.get(tid("canvas-link-remove")).trigger("click");
    expect(w!.emitted("remove-link")).toHaveLength(1);
    expect(w!.find(tid("canvas-note-resolve")).exists()).toBe(false);
  });

  it("speaks Vietnamese when the host provides vi", () => {
    w = mount(
      defineComponent({
        setup() {
          provideOfficeI18n("vi");
          return () => h(NoteDialog, { dialog: comment(true), cell: "C3" });
        },
      }),
    );
    expect(w.get(tid("canvas-note-dialog")).attributes("aria-label")).toBe("Bình luận ở C3");
    expect(w.get(tid("canvas-note-done")).text()).toBe("Đã giải quyết");
    expect(w.get(tid("canvas-note-resolve")).text()).toBe("Mở lại");
    expect(w.get(tid("canvas-note-save")).text()).toBe("Lưu");
    expect(w.findAll("button").map((b) => b.text())).toContain("Hủy");
  });
});
