// An IME's or the spell checker's `insertReplacementText`. The hidden textarea never
// keeps typed text (each `beforeinput` is prevented, a composition is cleared when it ends), so
// the event's target range lies in an empty textarea and replaces nothing there: its text goes
// in at the caret, or over the selection, once, like a typed key.
import { describe, expect, it, vi } from "vitest";
import { ref } from "vue";
import { wordInputHandlers } from "./wordInput";

function setup() {
  const typing = { insert: vi.fn(), paste: vi.fn(), release: vi.fn(), compositionEnd: vi.fn() };
  const area = document.createElement("textarea");
  const h = wordInputHandlers(typing as never, ref(area), () => true);
  return { typing, area, h };
}

function replacement(data: string | null, text?: string) {
  const e = new InputEvent("beforeinput", { inputType: "insertReplacementText", data, cancelable: true });
  if (text !== undefined) Object.defineProperty(e, "dataTransfer", { value: { getData: () => text } });
  return e;
}

describe("wordInputHandlers: insertReplacementText", () => {
  it("inserts the replacement once at the caret and keeps the textarea empty", () => {
    const { typing, area, h } = setup();
    const e = replacement("ấ");
    h.beforeInput(e);
    expect(e.defaultPrevented).toBe(true);
    expect(typing.insert).toHaveBeenCalledTimes(1);
    expect(typing.insert).toHaveBeenCalledWith("ấ");
    expect(area.value).toBe("");
  });

  it("takes the text from dataTransfer when data is null (WebKit)", () => {
    const { typing, h } = setup();
    h.beforeInput(replacement(null, "Mới"));
    expect(typing.insert).toHaveBeenCalledWith("Mới");
  });

  it("leaves a composition's marked text to the composition events", () => {
    const { typing, h } = setup();
    const e = new InputEvent("beforeinput", { inputType: "insertCompositionText", data: "mơ", isComposing: true, cancelable: true });
    h.beforeInput(e);
    expect(e.defaultPrevented).toBe(false);
    expect(typing.insert).not.toHaveBeenCalled();
    h.compositionEnd(new CompositionEvent("compositionend", { data: "mới" }));
    expect(typing.compositionEnd).toHaveBeenCalledWith("mới");
  });
});
