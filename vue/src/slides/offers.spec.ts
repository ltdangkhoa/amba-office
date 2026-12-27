// What only a host can do is offered only where the host does it. (In the toolbar: `SlideToolbar.spec.ts`.)
import { defineComponent, h, ref } from "vue";
import { describe, expect, it } from "vitest";
import { slideText, type SlidePort, type SlideShapeInfo, type SlideTextKey } from "./index";
import type { useSlideEdits } from "./useSlideEdits";
import { useSlideObjects } from "./useSlideObjects";

const Picker = defineComponent({ setup: () => () => h("div") });
const portWith = (PicturePicker: SlidePort["PicturePicker"]) => ({ t: (key: string) => slideText(key as SlideTextKey), host: () => null, file: { key: () => "f" }, PicturePicker }) as unknown as SlidePort<SlideTextKey>;

describe("a picture is offered only by a host that has some to pick from", () => {
  it("in the menu of a picture", () => {
    const edits = { editable: ref(true), canEdit: ref(true), isPpt: ref(false), saving: ref(false), lasting: (f: () => void) => f() } as unknown as ReturnType<typeof useSlideEdits>;
    const picture = { id: "4", name: "Picture 1", kind: "picture", element: "picture", rect: { x: 0, y: 0, w: 10, h: 10 } } as SlideShapeInfo;
    const ids = (picker: SlidePort["PicturePicker"]) => useSlideObjects({ edits, port: portWith(picker), layout: () => null, current: () => 0, t: (k) => slideText(k) }).shapeItems(picture).map((i) => i.id);
    expect(ids(Picker)).toContain("shape-replace-image");
    expect(ids(null)).not.toContain("shape-replace-image");
    expect(ids(null)).toContain("shape-delete");
  });
});
