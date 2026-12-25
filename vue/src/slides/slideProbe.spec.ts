import { describe, expect, it } from "vitest";
import { ref, shallowRef } from "vue";
import { slideProbe, type ProbeView } from "./slideProbe";
import { CHAR_W, fakeDeck } from "./slides.testkit";

function view() {
  const { layout } = fakeDeck([{ title: "Hello", body: ["One two"] }, { title: "Next" }], "7:1");
  const el = document.createElement("div");
  el.innerHTML = "<div data-testid='slides-main'></div>";
  (el.firstElementChild as HTMLElement).getBoundingClientRect = () => ({ left: 1000, top: 500 }) as DOMRect;
  const session: ProbeView["typing"]["session"] = shallowRef(null);
  const text = ref("");
  const v = { el, layout: shallowRef(layout), lists: shallowRef(new Map([[1, {}], [0, {}]])), current: ref(0), scale: ref(2), selection: { text }, typing: { session } };
  return { v, probe: slideProbe(v), session, text };
}

describe("slideProbe", () => {
  it("gives the deck, the slides drawn, and a slide's paragraphs and shapes", () => {
    const { v, probe } = view();
    expect([probe.version(), probe.slideCount(), probe.current(), probe.drawn()]).toEqual(["7:1", 2, 0, [0, 1]]);
    expect(probe.paragraphs(0).map((p) => [p.shape, p.outer, p.cell, p.paragraph, p.text])).toEqual([["2", "2", null, 0, "Hello"], ["3", "3", null, 0, "One two"]]);
    expect(probe.paragraphs(0)[0].lines).toEqual([{ x: 60, y: 40, w: 5 * CHAR_W, h: 30 }]);
    expect(probe.shapes(1).map((s) => s.id)).toEqual(v.layout.value!.slides[1].shapes.map((s) => s.id));
    v.layout.value = null as never;
    expect([probe.version(), probe.slideCount(), probe.paragraphs(0), probe.shapes(0)]).toEqual([null, 0, [], []]);
  });

  it("gives the place of a character on the slide shown, and none for text that is not there", () => {
    const { v, probe } = view();
    const at = { shape: "2", cell: null, paragraph: 0, offset: 3 };
    expect(probe.point(at)).toEqual({ x: 1000 + (60 + 3 * CHAR_W + 1) * 2, y: 500 + 55 * 2 });
    expect(probe.point({ ...at, offset: 6 })).toBeNull();
    expect(probe.point({ ...at, cell: [0, 0] })).toBeNull();
    v.current.value = 1;
    expect(probe.point({ ...at, shape: "3" })).toBeNull();
  });

  it("gives the caret and the selection while text is typed, else the text selected on the slide", () => {
    const { probe, session, text } = view();
    expect([probe.caret(), probe.selection()]).toEqual([null, null]);
    text.value = "two";
    expect(probe.selection()).toBe("two");
    session.value = { shape: 3, cell: null, para: 0, text: "One two", from: 0, to: 3 };
    expect(probe.caret()).toEqual({ shape: "3", cell: null, paragraph: 0, offset: 3 });
    expect(probe.selection()).toBe("One");
    session.value = { shape: 3, cell: null, para: 0, text: "One two", from: 2, to: 2 };
    expect(probe.selection()).toBeNull();
  });
});
