// A caret key that needs a page the layout does not have, or one that never comes: it is let go, and the page view
// does not stand still for it.
import { expect, it, vi } from "vitest";
import { ref, shallowRef } from "vue";
import { caretAims } from "./caretAim";
import { typingAim } from "./typingAim";

function keyThatNeeds(page: number, pageCount: number) {
  const pendingCaret = shallowRef(null);
  const navKey = vi.fn();
  const dropCaret = vi.fn();
  const o = { layout: ref({ pageCount, fileVersion: "1" }), lists: ref(0), missing: () => page, navKey, dropCaret, textOf: () => null, fragmentsOf: () => [], range: () => null, readPage: vi.fn() };
  const aim = typingAim({ o, ed: { aims: caretAims(pendingCaret), pendingCaret, saving: ref(false) }, session: ref(null) } as never, {} as never, 200);
  return { navKey, dropCaret, done: aim.nav({ key: "ArrowDown" } as KeyboardEvent) };
}

it("a page past the end is not asked for again and again", async () => {
  const k = keyThatNeeds(7, 2);
  await k.done;
  expect(k.navKey.mock.calls.length).toBeLessThan(5);
});

it("a page that does not come is waited for once", async () => {
  const k = keyThatNeeds(1, 2);
  await k.done;
  expect(k.navKey).toHaveBeenCalledTimes(1);
  expect(k.dropCaret).toHaveBeenCalledTimes(1);
});
