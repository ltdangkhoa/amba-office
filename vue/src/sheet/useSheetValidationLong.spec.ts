// A value missing from a list cut at 10,000 values is checked against the whole source by the
// host, as Excel checks the whole range.
import { describe, expect, it, vi } from "vitest";
import { ref } from "vue";
import type { ConfirmQuestion } from "../grid-controls/confirm";
import { useSheetValidation } from "./useSheetValidation";

// The test setup may have loaded the dialog already: read again, with the mock.
const { ask, read, accepts } = vi.hoisted(() => (vi.resetModules(), { ask: vi.fn(), read: vi.fn(), accepts: vi.fn() }));
vi.mock("../grid-controls/confirm", () => ({ askConfirm: ask }));

const truncated = { items: ["SKU-1"], values: ["SKU-1"], truncated: true, allowBlank: true, showErrorMessage: true, errorStyle: "stop", errorTitle: null, error: "Not a code" };

function setup() {
  const notes: string[] = [];
  ask.mockImplementation(async (q: ConfirmQuestion) => (notes.push(q.message), "confirm"));
  const v = useSheetValidation({
    host: { edit: { readValidationList: read, listAccepts: accepts }, file: { has: () => true, key: () => "f1" }, locale: () => "vi", text: (key: string) => key },
    grid: { layout: ref({ fileVersion: "v1" }), cellAt: () => null },
    sel: { active: ref({ row: 2, col: 1 }) },
    editor: { editable: ref(true), open: () => true, commit: async () => true },
    currentSheet: ref({ name: "S" }),
    showNotice: () => {},
  } as never);
  return { v, notes };
}

describe("useSheetValidation over a truncated list", () => {
  it("asks the host for a value past the offered items", async () => {
    read.mockResolvedValue(truncated);
    accepts.mockImplementation(async (...[, , , value]: string[]) => value === "SKU-1500");
    const { v, notes } = setup();
    expect(await v.allows("S", 2, 1, "SKU-1500")).toBe(true);
    expect(await v.allows("S", 2, 1, "SKU-9999")).toBe(false);
    expect(notes).toEqual(["Not a code"]);
    expect(accepts).toHaveBeenCalledWith("S", 2, 1, "SKU-1500", "vi");
    // A listed item is not asked about.
    accepts.mockClear();
    expect(await v.allows("S", 2, 1, "sku-1")).toBe(true);
    expect(accepts).not.toHaveBeenCalled();
  });

  it("a rule with its arrow hidden shows no ▾ but still checks typed values", async () => {
    read.mockResolvedValue({ ...truncated, truncated: false, arrowHidden: true });
    accepts.mockResolvedValue(null);
    const { v, notes } = setup();
    await new Promise((r) => setTimeout(r, 0));
    expect(v.rule.value?.arrowHidden).toBe(true);
    expect(v.hasList.value).toBe(false);
    expect(v.show()).toBe(false);
    expect(await v.allows("S", 2, 1, "sku-1")).toBe(true);
    expect(await v.allows("S", 2, 1, "SKU-9")).toBe(false);
    expect(notes).toEqual(["Not a code"]);
  });
});
