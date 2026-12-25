/** What the studio puts around the document editors: their dialogs, and the zoom in their bars. */
import { DialogContent, DialogDescription, DialogOverlay, DialogPortal, DialogRoot, DialogTitle } from "reka-ui";
import { h, type FunctionalComponent } from "vue";
import { t } from "../i18n";

const Content: FunctionalComponent<{ showClose?: boolean }> = (_, { attrs, slots }) =>
  h(DialogPortal, () => [h(DialogOverlay, { class: "dialog-back" }), h(DialogContent, { ...attrs, class: ["dialog", attrs.class] }, slots)]);
Content.props = ["showClose"];
Content.inheritAttrs = false;

type ZoomEvents = { step: (dir: 1 | -1) => void; fit: () => void };
/** Its test ids are those the editor's scenarios look for. */
export const ZoomCluster: FunctionalComponent<{ prefix: string; percent: number; fit: boolean; fitLabel: string }, ZoomEvents> = (p, { emit, slots }) => {
  const step = (dir: 1 | -1, name: "out" | "in", sign: string, label: string) =>
    h("button", { type: "button", class: "button icon", title: label, "aria-label": label, "data-testid": `${p.prefix}-zoom-${name}`, onClick: () => emit("step", dir) }, sign);
  return [
    slots.default?.(),
    step(-1, "out", "−", t("zoom_out")),
    h("span", { class: "zoom-percent", "data-testid": `${p.prefix}-zoom` }, `${p.percent}%`),
    step(1, "in", "+", t("zoom_in")),
    h("button", { type: "button", class: "button icon", "aria-pressed": p.fit, "data-testid": `${p.prefix}-zoom-fit`, onClick: () => emit("fit") }, p.fitLabel),
  ];
};
ZoomCluster.props = ["prefix", "percent", "fit", "fitLabel"];
ZoomCluster.emits = ["step", "fit"];

export const dialog = { Dialog: DialogRoot, DialogContent: Content, DialogTitle, DialogDescription };
