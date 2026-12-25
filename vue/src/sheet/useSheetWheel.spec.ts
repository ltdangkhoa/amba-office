// The grid takes the wheel and moves the scroller inside its own paint.
import { afterEach, describe, expect, it, vi } from "vitest";
import { mount, type VueWrapper } from "@vue/test-utils";
import { defineComponent, h, ref } from "vue";
import { useSheetWheel } from "./useSheetWheel";

function setup(zoom = 1, onScroll?: () => void) {
  const scroller = ref<HTMLElement | null>(null);
  const schedule = vi.fn();
  let api!: ReturnType<typeof useSheetWheel>;
  const w = mount(
    defineComponent({
      setup() {
        api = useSheetWheel({ scroller, zoom: () => zoom, schedule, onScroll });
        return () => h("div", { ref: scroller, style: "overflow:auto" }, [h("div", { class: "list", style: "overflow-y:auto" }, [h("span", { class: "item" })])]);
      },
    }),
    { attachTo: document.body },
  );
  const el = scroller.value!;
  const box = { scrollTop: 0, scrollLeft: 0, scrollHeight: 10_000, scrollWidth: 3000, clientHeight: 500, clientWidth: 800 };
  for (const k of Object.keys(box) as Array<keyof typeof box>) {
    Object.defineProperty(el, k, {
      configurable: true,
      get: () => box[k],
      // The scroller keeps whole pixels, like WebKit.
      set: (v: number) => void (box[k] = Math.round(v)),
    });
  }
  return { w, el, box, schedule, api: () => api };
}

const wheel = (init: WheelEventInit) => new WheelEvent("wheel", { bubbles: true, cancelable: true, ...init });

describe("useSheetWheel", () => {
  let w: VueWrapper | null = null;
  afterEach(() => {
    w?.unmount();
    w = null;
  });

  it("takes trackpad deltas and moves the scroller only when the paint applies them", () => {
    const t = setup();
    w = t.w;
    const e1 = wheel({ deltaY: 30.4 });
    const e2 = wheel({ deltaY: 12 });
    t.el.dispatchEvent(e1);
    t.el.dispatchEvent(e2);
    expect(e1.defaultPrevented).toBe(true);
    expect(t.schedule).toHaveBeenCalledTimes(2);
    expect(t.box.scrollTop).toBe(0); // nothing moves before the paint
    t.api().apply();
    expect(t.box.scrollTop).toBe(42);
    // The rounded-away 0.4 px is kept for the next paint.
    t.el.dispatchEvent(wheel({ deltaY: 0.3 }));
    t.api().apply();
    expect(t.box.scrollTop).toBe(43);
  });

  it("scrolls by rows for a mouse's line deltas (zoomed) and sideways with shift, clamped to the range", () => {
    const t = setup(2);
    w = t.w;
    t.el.dispatchEvent(wheel({ deltaY: 3, deltaMode: 1 }));
    t.api().apply();
    expect(t.box.scrollTop).toBe(120);
    t.el.dispatchEvent(wheel({ deltaY: -99_999 }));
    t.api().apply();
    expect(t.box.scrollTop).toBe(0);
    w.unmount();
    const s = setup(2);
    w = s.w;
    s.el.dispatchEvent(wheel({ deltaY: 2, deltaMode: 1, shiftKey: true }));
    s.api().apply();
    expect([s.box.scrollLeft, s.box.scrollTop]).toEqual([80, 0]);
  });

  it("leaves Ctrl/⌘ + wheel to the zoom and a scrollable list to itself; scrollTo drops pending deltas", () => {
    const t = setup();
    w = t.w;
    const zoom = wheel({ deltaY: 10, ctrlKey: true });
    t.el.dispatchEvent(zoom);
    expect(zoom.defaultPrevented).toBe(false);
    const list = t.el.querySelector<HTMLElement>(".list")!;
    Object.defineProperty(list, "scrollHeight", { value: 400 });
    Object.defineProperty(list, "clientHeight", { value: 100 });
    const inList = wheel({ deltaY: 10 });
    t.el.querySelector(".item")!.dispatchEvent(inList);
    expect(inList.defaultPrevented).toBe(false);
    t.el.dispatchEvent(wheel({ deltaY: 50 }));
    t.api().clear();
    t.api().apply();
    expect(t.box.scrollTop).toBe(0);
  });

  it("lets a sideways trackpad swipe turn vertical at once, with no axis lock", () => {
    const t = setup();
    w = t.w;
    // A horizontal fling with momentum events every 8 ms, then the finger turns vertical.
    for (let i = 0; i < 10; i++) t.el.dispatchEvent(wheel({ deltaX: 30 }));
    t.el.dispatchEvent(wheel({ deltaY: 40 }));
    t.api().apply();
    expect([t.box.scrollLeft, t.box.scrollTop]).toEqual([300, 40]);
  });

  it("moves both axes of a diagonal swipe", () => {
    const t = setup();
    w = t.w;
    t.el.dispatchEvent(wheel({ deltaX: 2, deltaY: 30 }));
    t.el.dispatchEvent(wheel({ deltaX: 25, deltaY: 5 }));
    t.api().apply();
    expect([t.box.scrollLeft, t.box.scrollTop]).toEqual([27, 35]);
  });

  it("calls onScroll for each wheel event it takes, not for one it leaves", () => {
    const onScroll = vi.fn();
    const t = setup(1, onScroll);
    w = t.w;
    t.el.dispatchEvent(wheel({ deltaY: 10 }));
    t.el.dispatchEvent(wheel({ deltaY: 10, ctrlKey: true }));
    expect(onScroll).toHaveBeenCalledTimes(1);
  });
});
