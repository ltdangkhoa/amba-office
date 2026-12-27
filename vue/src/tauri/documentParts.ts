/** What stands around the document editors: their dialogs, and the zoom in their bars. */
import { DialogContent, DialogDescription, DialogOverlay, DialogPortal, DialogRoot, DialogTitle } from "reka-ui";
import { h, type FunctionalComponent } from "vue";
import type { Words } from "./words";

const Content: FunctionalComponent<{ showClose?: boolean }> = (_, { attrs, slots }) =>
  h(DialogPortal, () => [h(DialogOverlay, { class: "office-dialog-back" }), h(DialogContent, { ...attrs, class: ["office-dialog", attrs.class] }, slots)]);
Content.props = ["showClose"];
Content.inheritAttrs = false;

type ZoomEvents = { step: (dir: 1 | -1) => void; fit: () => void };
type ZoomProps = { prefix: string; percent: number; fit: boolean; fitLabel: string };
/** Its test ids are those the editor's scenarios look for. */
export function zoomCluster({ t }: Pick<Words, "t">): FunctionalComponent<ZoomProps, ZoomEvents> {
  const ZoomCluster: FunctionalComponent<ZoomProps, ZoomEvents> = (p, { emit, slots }) => {
    const step = (dir: 1 | -1, name: "out" | "in", sign: string, label: string) =>
      h("button", { type: "button", class: "office-button office-icon-button", title: label, "aria-label": label, "data-testid": `${p.prefix}-zoom-${name}`, onClick: () => emit("step", dir) }, sign);
    return [
      slots.default?.(),
      step(-1, "out", "−", t("zoom_out")),
      h("span", { class: "office-zoom-percent", "data-testid": `${p.prefix}-zoom` }, `${p.percent}%`),
      step(1, "in", "+", t("zoom_in")),
      h("button", { type: "button", class: "office-button office-icon-button", "aria-pressed": p.fit, "data-testid": `${p.prefix}-zoom-fit`, onClick: () => emit("fit") }, p.fitLabel),
    ];
  };
  ZoomCluster.props = ["prefix", "percent", "fit", "fitLabel"];
  ZoomCluster.emits = ["step", "fit"];
  return ZoomCluster;
}

export const dialog = { Dialog: DialogRoot, DialogContent: Content, DialogTitle, DialogDescription };
