import { createApp, h } from "vue";
import { describe, expect, it } from "vitest";
import { provideSlidePort, slideEditErrorOf, slideTextErrorOf, useSlidePort, type SlidePort } from "./index";

describe("the slide port", () => {
  it("is found below the view that provides it, and missed with a clear error", () => {
    const port = { t: (k: string) => `t:${k}` } as unknown as SlidePort;
    let got: SlidePort | null = null;
    const Child = { setup: () => ((got = useSlidePort()), () => null) };
    createApp({ setup: () => (provideSlidePort(port), () => h(Child)) }).mount(document.createElement("div"));
    expect(got).toBe(port);
    const app = createApp(Child);
    app.config.warnHandler = () => {};
    expect(() => app.mount(document.createElement("div"))).toThrow("No slide port");
  });

  it("reads a host's refusal as it is, and anything else as a failure with its message", () => {
    const refusal = { kind: "refused", reason: "field", message: "" };
    expect(slideTextErrorOf(refusal)).toBe(refusal);
    const busy = { kind: "busy", message: "in use" };
    expect(slideEditErrorOf(busy)).toBe(busy);
    expect(slideEditErrorOf(new Error("no disk"))).toEqual({ kind: "failed", message: "no disk" });
    expect(slideTextErrorOf("gone")).toEqual({ kind: "failed", message: "gone" });
  });
});
