// The place history box over fake boxes: loading, failed, empty (the host's text), entries with
// the default actor and with a host actor (name, badge, reason, the agent colour hook), a shape's
// summary instead of old → new, undo (only with canUndo, off while busy, the failure note), the
// row's hover line, the title and tip overrides, Esc / × closing, and vi strings.
import { afterEach, describe, expect, it } from "vitest";
import { defineComponent, h, nextTick } from "vue";
import { mount, type DOMWrapper, type VueWrapper } from "@vue/test-utils";
import { provideOfficeI18n } from "../i18n";
import PlaceHistory from "./PlaceHistory.vue";
import type { PlaceHistoryBox, PlaceHistoryEntry } from "./history";
import type { HostActor } from "../lib/hostAction";

let w: VueWrapper | null = null;
afterEach(() => {
  w?.unmount();
  w = null;
});

type Entry = PlaceHistoryEntry & { runId: string | null };
const AGENT: Entry = { revisionId: "r2", at: "2026-03-04T10:20:00Z", writer: "agent", runId: "run1", source: { label: "Books" }, reason: "Fix the total", oldText: "10", newText: "12" };
const OWNER: Entry = { revisionId: "r1", at: "2026-03-03T09:00:00Z", writer: "owner", runId: null, source: null, reason: null, oldText: "", newText: "10" };
const SHAPE: Entry = { revisionId: "r3", at: "not a time", writer: "external", runId: null, source: null, reason: null, oldText: "", newText: "", changes: ["moved", "fill"], undo: null };
const box = (entries: Entry[] | null, o: Partial<PlaceHistoryBox<Entry>> = {}): PlaceHistoryBox<Entry> => ({
  a1: "B2",
  loading: false,
  failed: false,
  history: entries ? { entries, truncated: false } : null,
  ...o,
});
const tid = (id: string) => `[data-testid='${id}']`;
const open = (props: Record<string, unknown>) => {
  w = mount(PlaceHistory, { props: props as never, attachTo: document.body });
  return w;
};
const part = (e: Pick<DOMWrapper<Element>, "find" | "get">, id: string) => (e.find(tid(id)).exists() ? e.get(tid(id)).text() : "");

describe("PlaceHistory", () => {
  it("shows loading, failed and the empty text (the host's when given)", async () => {
    open({ box: box(null, { loading: true }) });
    expect(w!.get(tid("cell-history-loading")).text()).toBe("Reading history…");
    await w!.setProps({ box: box(null, { failed: true }) });
    expect(w!.get(tid("cell-history-failed")).text()).toBe("Could not read this cell's history.");
    await w!.setProps({ box: box([]) });
    expect(w!.get(tid("cell-history-empty")).text()).toBe("No recorded change to this cell yet.");
    await w!.setProps({ empty: "No change to this paragraph yet." });
    expect(w!.get(tid("cell-history-empty")).text()).toBe("No change to this paragraph yet.");
  });

  it("lists entries newest first with the default actor, when, reason and old → new", async () => {
    open({ box: box([AGENT, OWNER]) });
    await nextTick();
    const root = w!.get(tid("cell-history"));
    expect(root.attributes("aria-label")).toBe("History of B2");
    expect(root.attributes("data-cell")).toBe("B2");
    expect(document.activeElement).toBe(root.element);
    expect(w!.get(tid("cell-history-title")).text()).toBe("History of B2");
    const rows = w!.findAll(tid("cell-history-entry"));
    expect(rows.map((r) => r.attributes("data-writer"))).toEqual(["agent", "owner"]);
    expect(part(rows[0], "cell-history-who")).toBe("Books");
    expect(rows[0].get(tid("cell-history-who")).classes()).toContain("agent");
    expect(rows[0].get(tid("cell-history-who")).classes()).toContain("ao:text-primary");
    expect(rows[0].find(tid("cell-history-chip")).exists()).toBe(false);
    expect(part(rows[0], "cell-history-reason")).toBe("Fix the total");
    expect(part(rows[0], "cell-history-old")).toBe("10");
    expect(part(rows[0], "cell-history-new")).toBe("12");
    expect(part(rows[0], "cell-history-when")).not.toBe("");
    expect(part(rows[1], "cell-history-who")).toBe("You");
    expect(rows[1].get(tid("cell-history-who")).classes()).not.toContain("ao:text-primary");
    expect(part(rows[1], "cell-history-old")).toBe("∅");
    expect(rows[1].find(tid("cell-history-reason")).exists()).toBe(false);
    expect(rows[0].attributes("title")).toMatch(/^Books · .+ · “Fix the total” · 10 → 12$/);
  });

  it("names authors with the host's actor: name, badge and reason", () => {
    const actor = (e: Entry): HostActor =>
      e.writer === "agent" ? { kind: "agent", name: "Bookkeeper", badge: "Suite", reason: `Why: ${e.reason}` } : { kind: "user", name: "Me" };
    open({ box: box([AGENT, OWNER]), actor });
    const rows = w!.findAll(tid("cell-history-entry"));
    expect(part(rows[0], "cell-history-who")).toBe("Bookkeeper");
    expect(part(rows[0], "cell-history-chip")).toBe("Suite");
    expect(part(rows[0], "cell-history-reason")).toBe("Why: Fix the total");
    expect(part(rows[1], "cell-history-who")).toBe("Me");
    expect(rows[1].find(tid("cell-history-chip")).exists()).toBe(false);
  });

  it("summarises a shape's change instead of old → new; a bad time shows nothing", () => {
    open({ box: box([SHAPE]) });
    const row = w!.get(tid("cell-history-entry"));
    expect(part(row, "cell-history-summary")).toBe("Moved · Fill changed");
    expect(row.find(tid("cell-history-old")).exists()).toBe(false);
    expect(part(row, "cell-history-when")).toBe("");
    expect(part(row, "cell-history-who")).toBe("Edited elsewhere");
  });

  it("offers undo only with canUndo on an undoable row, off while busy, with the failure note", async () => {
    const undoable: Entry = { ...AGENT, changes: ["text"], undo: { revisionId: "r2", key: "k" } };
    open({ box: box([undoable, OWNER]) });
    expect(w!.find(tid("cell-history-undo")).exists()).toBe(false);
    await w!.setProps({ canUndo: true });
    const undo = w!.findAll(tid("cell-history-undo"));
    expect(undo).toHaveLength(1);
    expect(undo[0].text()).toBe("Undo this change");
    await undo[0].trigger("click");
    expect(w!.emitted("undo")).toEqual([[undoable]]);
    await w!.setProps({ box: box([undoable], { busy: true, undoFailed: true, undoError: "conflict" }) });
    expect((w!.get(tid("cell-history-undo")).element as HTMLButtonElement).disabled).toBe(true);
    expect(w!.get(tid("cell-history-undo-failed")).attributes("title")).toBe("conflict");
  });

  it("takes the host's title and tip, notes truncation, and closes with Esc or ×", async () => {
    const outer: string[] = [];
    document.body.addEventListener("keydown", (e) => outer.push(e.key));
    open({ box: { ...box([OWNER]), history: { entries: [OWNER], truncated: true } }, title: "Paragraph 3 history", tip: "Host tip" });
    expect(w!.get(tid("cell-history-title")).text()).toBe("Paragraph 3 history");
    expect(w!.find(tid("cell-history-truncated")).exists()).toBe(true);
    await w!.get(tid("cell-history")).trigger("keydown", { key: "Escape" });
    await w!.get(tid("cell-history-close")).trigger("click");
    expect(w!.emitted("close")).toHaveLength(2);
    expect(outer).toEqual([]);
  });

  it("speaks Vietnamese when the host provides vi", () => {
    w = mount(
      defineComponent({
        setup() {
          provideOfficeI18n("vi");
          return () => h(PlaceHistory, { box: box([OWNER]) });
        },
      }),
    );
    expect(w.get(tid("cell-history-title")).text()).toBe("Lịch sử ô B2");
    expect(w.get(tid("cell-history-who")).text()).toBe("Bạn");
    expect(w.get(tid("cell-history-close")).attributes("aria-label")).toBe("Đóng");
  });
});
