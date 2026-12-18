// The notes overlay over fake boxes: cut ants, corners (agent dot, resolved), the popover's
// placement (right of the cell, or left when it would not fit), `live` only under the pointer,
// the thread with the host's badge and tip, a resolved note collapsed, and the host actions
// (drawn generically, run with the note, none drawn when the host gives none), plus vi.
import { afterEach, describe, expect, it, vi } from "vitest";
import { defineComponent, h } from "vue";
import { mount, type VueWrapper } from "@vue/test-utils";
import { provideOfficeI18n } from "../i18n";
import NoteLayer from "./NoteLayer.vue";
import type { NoteAction, NoteThread } from "./notes";

let w: VueWrapper | null = null;
afterEach(() => {
  w?.unmount();
  w = null;
});

type Note = NoteThread & { place: string };
const note = (o: Partial<Note> = {}): Note => ({
  place: "Grid!B2",
  author: "Owner",
  text: "Check this",
  byAgent: false,
  done: false,
  replies: [{ author: "Bot", text: "Matches", byAgent: true }],
  ...o,
});
const box = { left: 100, top: 40, width: 80, height: 20 };
const tid = (id: string) => `[data-testid='${id}']`;
const mountLayer = (props: Record<string, unknown>) => {
  w = mount(
    defineComponent({ render: () => h("div", { class: "host" }, [h(NoteLayer, { cut: [], corners: [], popover: null, viewWidth: 900, ...props })]) }),
  );
  return w;
};

describe("NoteLayer", () => {
  it("draws the cut ants and the corners in overlay pixels", () => {
    mountLayer({
      cut: [{ left: 10, top: 20, width: 30, height: 40 }],
      corners: [
        { ...box, key: "1:1" },
        { left: 0, top: 0, width: 50, height: 20, key: "2:2", agent: true, done: true },
      ],
    });
    const ants = w!.get(tid("canvas-cut-ants"));
    expect(ants.attributes("style")).toBe("left: 10px; top: 20px; width: 30px; height: 40px;");
    expect(ants.classes()).toEqual(expect.arrayContaining(["grid-overlay", "cut-ants"]));
    const corners = w!.findAll(tid("canvas-note-corner"));
    expect(corners).toHaveLength(2);
    expect(corners[0].attributes("style")).toBe("left: 173px; top: 40px;");
    expect(corners[0].classes()).not.toContain("done");
    expect(corners[0].attributes("data-agent")).toBeUndefined();
    expect(corners[1].classes()).toContain("done");
    expect(corners[1].attributes("data-done")).toBe("true");
    expect(corners[1].attributes("data-agent")).toBe("true");
    const dots = w!.findAll(tid("canvas-note-agent-badge"));
    expect(dots).toHaveLength(1);
    expect(dots[0].attributes("style")).toBe("left: 37px; top: 1px;");
  });

  it("opens the popover right of the cell, or left of it near the edge; live only when hovered", () => {
    mountLayer({ popover: { box, comment: note(), hovered: true } });
    const p = w!.get(tid("canvas-note-popover"));
    expect(p.attributes("style")).toBe("left: 184px; top: 40px;");
    expect(p.classes()).toContain("live");
    w!.unmount();
    mountLayer({ popover: { box, comment: note() }, viewWidth: 400 });
    const q = w!.get(tid("canvas-note-popover"));
    expect(q.attributes("style")).toBe("right: 304px; top: 40px;");
    expect(q.classes()).not.toContain("live");
  });

  it("shows the thread with the host's badge and tip on an agent's note", () => {
    mountLayer({ popover: { box, comment: note({ byAgent: true, author: "Bot" }), hovered: true }, agentBadge: "Helper", agentTip: "An agent wrote this." });
    const entries = w!.findAll(tid("canvas-note-entry"));
    expect(entries.map((e) => e.attributes("data-agent"))).toEqual(["true", "true"]);
    expect(w!.findAll(tid("canvas-note-agent-chip")).map((c) => c.text())).toEqual(["Helper", "Helper"]);
    expect(w!.findAll(tid("canvas-note-agent-help"))).toHaveLength(1);
    expect(entries[1].text()).toContain("Matches");
  });

  it("badges with 'Agent' and no tip by default", () => {
    mountLayer({ popover: { box, comment: note(), hovered: false } });
    expect(w!.get(tid("canvas-note-agent-chip")).text()).toBe("Agent");
    expect(w!.find(tid("canvas-note-agent-help")).exists()).toBe(false);
  });

  it("collapses a resolved note to its first entry with Resolved and the reply count", () => {
    mountLayer({ popover: { box, comment: note({ done: true }), hovered: true } });
    expect(w!.get(tid("canvas-note-popover-done")).text()).toBe("Resolved1 replies");
    const entries = w!.findAll(tid("canvas-note-entry"));
    expect(entries).toHaveLength(1);
    expect(entries[0].classes()).toContain("muted");
  });

  it("draws the host's actions and runs them with the shown note", async () => {
    const history = vi.fn();
    const ask = vi.fn();
    const shown = note();
    const actions: NoteAction<Note>[] = [
      { id: "history", label: "Cell history", run: history },
      { id: "ask", label: "Ask about this note", icon: "mdi:history", title: "Opens the chat", run: ask },
    ];
    mountLayer({ popover: { box, comment: shown, hovered: true }, actions });
    const links = w!.findAll(".note-link");
    expect(links.map((l) => l.attributes("data-testid"))).toEqual(["canvas-note-history", "canvas-note-ask"]);
    expect(links.map((l) => l.text())).toEqual(["Cell history", "Ask about this note"]);
    expect(links[0].find("svg").exists()).toBe(false);
    expect(links[1].find("svg").exists()).toBe(true);
    expect(links[1].attributes("title")).toBe("Opens the chat");
    await links[1].trigger("click");
    expect(ask).toHaveBeenCalledWith(shown);
    expect(history).not.toHaveBeenCalled();
    await links[0].trigger("click");
    expect(history).toHaveBeenCalledWith(shown);
  });

  it("draws no action row when the host gives none", () => {
    mountLayer({ popover: { box, comment: note(), hovered: true } });
    expect(w!.find(".note-actions").exists()).toBe(false);
  });

  it("speaks Vietnamese when the host provides vi", () => {
    w = mount(
      defineComponent({
        setup() {
          provideOfficeI18n("vi");
          return () => h(NoteLayer, { cut: [], corners: [], popover: { box, comment: note({ done: true, replies: [] }) }, viewWidth: 900 });
        },
      }),
    );
    expect(w.get(tid("canvas-note-popover-done")).text()).toBe("Đã giải quyết");
  });
});
