// What only a host can do is offered only where the host does it.
import { ref } from "vue";
import { describe, expect, it } from "vitest";
import { useWordImage, type WordImageOptions } from "./useWordImage";

describe("a picture is offered only by a host that has some to pick from", () => {
  const ids = (pickable: boolean) => useWordImage({ editor: { editable: ref(true), readOnly: ref(false) }, t: (k: string) => k, lists: () => new Map(), layout: () => null, fragmentsOf: () => [], pickable } as unknown as WordImageOptions).controls.value.map((c) => c.id);
  it("in the format bar", () => {
    expect(ids(true)).toContain("insertImage");
    expect(ids(false)).toEqual([]);
  });
});
