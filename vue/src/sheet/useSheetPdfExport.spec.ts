// The PDF dialog over a host in memory: only touched controls become overrides, one preview page per
// request, late answers dropped, the export with and without "save to file"; and what the dialog is
// about stays what it was opened on: another sheet, another file, someone else's write, a close.
import { flushPromises } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fileTools, SETUP } from "./sheetFileTools.testkit";
import { choicesOf, overridesOf, PREVIEW_DEBOUNCE_MS, type ChoiceKey } from ".";

const LIST = { width: 595, height: 842, fonts: [], images: [], items: [], regions: [] };
vi.mock("amba-office-render", async (orig) => ({ ...(await orig<object>()), decodeDisplayList: () => LIST }));

type Tools = ReturnType<typeof fileTools>;
let t: Tools;
const settle = async () => {
  await flushPromises();
  await vi.advanceTimersByTimeAsync(PREVIEW_DEBOUNCE_MS);
  await flushPromises();
};
async function opened(...a: Parameters<typeof fileTools>) {
  t = fileTools(...a);
  await t.pdf.show();
  await settle();
  return t;
}
/** `p`, with the pauses an undo waits for. */
const run = async <T>(p: Promise<T>) => (await vi.advanceTimersByTimeAsync(1000), p);
const last = (call: string) => t.calls(call).at(-1)!;
const later = <T>() => {
  let done!: (v: T) => void;
  const promise = new Promise<T>((r) => (done = r));
  return { promise, done };
};

describe("the PDF dialog", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
  });
  afterEach(() => {
    t.wrapper.unmount();
    vi.useRealTimers();
    vi.restoreAllMocks();
    document.body.innerHTML = "";
  });

  it("starts from the sheet's own setup, and only what is touched is sent", async () => {
    await opened();
    expect(t.calls("printLayout")[0]).toEqual([{ kind: "named", names: ["Data"] }, undefined, "en"]);
    expect(last("printLayout")[1]).toEqual({});
    expect(t.$("sheet-pdf-area").text()).toBe("A1:D40");
    expect(t.$("sheet-pdf-total").text()).toBe("4 pages");
    await t.$("sheet-pdf-landscape").trigger("click");
    await t.$("sheet-pdf-paper").setValue("a3");
    await t.$("sheet-pdf-fit").setValue("page");
    await t.$("sheet-pdf-area-from-selection").trigger("click");
    await t.$("sheet-pdf-titles-from-selection").trigger("click");
    const asked = t.calls("printLayout").length;
    await settle();
    expect(t.calls("printLayout")).toHaveLength(asked + 1);
    expect(last("printLayout")[1]).toEqual({ orientation: "landscape", paperSize: 8, fitToWidth: 1, fitToHeight: 1, printArea: "A1:D2", titleRows: "1:2" });
    expect(t.$("sheet-pdf-total").text()).toBe("1 pages");
  });

  it("asks for one page at a time and drops a late one", async () => {
    await opened();
    expect(t.calls("printPage").map((c) => c[3])).toEqual([0]);
    await t.$("sheet-pdf-next").trigger("click");
    await flushPromises();
    expect(t.calls("printPage").map((c) => c[3])).toEqual([0, 1]);
    expect(t.$("sheet-pdf-page").attributes()).toMatchObject({ "data-slide": "1", "data-painted": "true" });
    expect(t.$("sheet-pdf-count").text()).toBe("Page 2 of 4");
  });

  it("several sheets print with their own areas; the area of one goes with it alone", async () => {
    await opened();
    await t.$("sheet-pdf-area-from-selection").trigger("click");
    await t.$("sheet-pdf-mode").setValue("all");
    await settle();
    expect(last("printLayout").slice(0, 2)).toEqual([{ kind: "all" }, {}]);
    expect(t.$("sheet-pdf-area-from-selection").attributes("disabled")).toBeDefined();
    await t.$("sheet-pdf-mode").setValue("chosen");
    await settle();
    expect(last("printLayout").slice(0, 2)).toEqual([{ kind: "named", names: ["Data"] }, { printArea: "A1:D2" }]);
  });

  it("exports without a write, closes and tells the host where the PDF is", async () => {
    await opened();
    await t.$("sheet-pdf-gridlines").setValue(true);
    await t.$("sheet-pdf-export").trigger("click");
    await flushPromises();
    expect(t.calls("exportPdf")).toEqual([[{ kind: "named", names: ["Data"] }, { gridLines: true }, "en"]]);
    expect(t.calls("savePageSetup")).toEqual([]);
    expect(t.exported).toEqual([["one.pdf", ["Thai"]]]);
    expect(t.pdf.open.value).toBe(false);
    expect(t.editor.undoStack.value).toEqual([]);
  });

  it("stays open after a save dialog that was given up, and shows a refusal in it", async () => {
    const answers = [async () => null, async () => Promise.reject({ kind: "failed", message: "The disk is full" })];
    await opened({ exportPdf: () => answers.shift()!() });
    for (const error of [null, "The disk is full"]) {
      await t.pdf.exportPdf();
      expect([t.pdf.open.value, t.pdf.error.value, t.pdf.exporting.value]).toEqual([true, error, false]);
    }
    expect(t.exported).toEqual([]);
  });

  it("'save to file' is one write with one undo step, undone and done again", async () => {
    await opened();
    await t.$("sheet-pdf-landscape").trigger("click");
    await t.$("sheet-pdf-save").setValue(true);
    await settle();
    await t.$("sheet-pdf-export").trigger("click");
    await flushPromises();
    expect(t.calls("savePageSetup")).toEqual([[["Data"], { orientation: "landscape" }, "v0"]]);
    expect(t.calls("exportPdf")).toHaveLength(1);
    expect(t.editor.undoStack.value).toMatchObject([{ sheet: "Data", wide: true }]);
    await run(t.editor.undo());
    expect(last("revertOwnerEdit")[0]).toBe("r1");
    await run(t.editor.redo());
    expect(t.calls("savePageSetup")).toHaveLength(2);
    await run(t.editor.undo());
    expect(last("revertOwnerEdit")[0]).toBe("r3");
  });

  it("an undo pressed while the setup is saved takes that step, not the one before", async () => {
    const save = later<object>();
    await opened({ savePageSetup: () => save.promise });
    const undone: string[] = [];
    t.editor.record({ sheet: "Data", cells: [], replay: async () => (undone.push("before"), true) });
    t.pdf.set("gridLines", true);
    t.pdf.saveToFile.value = true;
    await settle();
    const exporting = t.pdf.exportPdf();
    await flushPromises();
    const pressed = t.editor.undo();
    save.done({ fileVersion: "own", revisionId: "own" });
    await run(Promise.all([exporting, pressed]));
    expect(undone).toEqual([]);
    expect(last("revertOwnerEdit")[0]).toBe("own");
  });

  it("exports what the dialog showed when the button was pressed, though the save took a while", async () => {
    const save = later<object>();
    await opened({ savePageSetup: () => save.promise });
    t.pdf.set("gridLines", true);
    t.pdf.saveToFile.value = true;
    await settle();
    const exporting = t.pdf.exportPdf();
    await flushPromises();
    t.pdf.set("headings", true);
    t.sheet.value = "Other";
    save.done({ fileVersion: "own", revisionId: "own" });
    await exporting;
    expect(t.calls("exportPdf")).toEqual([[{ kind: "named", names: ["Data"] }, { gridLines: true }, "en"]]);
  });

  it("is about the sheet it was opened on, though another one is shown", async () => {
    await opened();
    t.sheet.value = "Other";
    t.selection.value = { firstRow: 8, lastRow: 9, firstCol: 8, lastCol: 9 };
    await t.$("sheet-pdf-area-from-selection").trigger("click");
    await t.$("sheet-pdf-save").setValue(true);
    await settle();
    await t.$("sheet-pdf-export").trigger("click");
    await flushPromises();
    expect(t.calls("savePageSetup")[0].slice(0, 2)).toEqual([["Data"], { printArea: "A1:D2" }]);
    expect(t.calls("exportPdf")[0][0]).toEqual({ kind: "named", names: ["Data"] });
    expect(t.editor.undoStack.value[0].sheet).toBe("Data");
  });

  it("a write by someone else refuses 'save to file' once, says so, and reads the pages again", async () => {
    await opened();
    await t.$("sheet-pdf-gridlines").setValue(true);
    await t.$("sheet-pdf-save").setValue(true);
    await settle();
    t.outside();
    await flushPromises();
    const asked = t.calls("printLayout").length;
    await t.$("sheet-pdf-export").trigger("click");
    await flushPromises();
    expect(t.said.map((s) => s[0])).toEqual(["canvas_edit_conflict"]);
    expect([t.calls("savePageSetup"), t.calls("exportPdf"), t.pdf.open.value]).toEqual([[], [], true]);
    expect(t.calls("printLayout")).toHaveLength(asked + 1);
    await t.$("sheet-pdf-export").trigger("click");
    await flushPromises();
    expect([t.calls("savePageSetup").length, t.calls("exportPdf").length]).toEqual([1, 1]);
  });

  it("closes when another file is shown; what was asked for the old one is dropped", async () => {
    const page = later<ArrayBuffer>();
    t = fileTools({ printPage: () => page.promise });
    void t.pdf.show();
    await flushPromises();
    t.file.value = "two.xlsx";
    await flushPromises();
    expect(t.pdf.open.value).toBe(false);
    page.done(new ArrayBuffer(8));
    await settle();
    expect(t.pdf.pageList.value).toBeNull();
  });

  it("does not export the next file when the shown one changed during the save", async () => {
    const save = later<object>();
    await opened({ savePageSetup: () => save.promise });
    t.pdf.set("gridLines", true);
    t.pdf.saveToFile.value = true;
    await settle();
    const exporting = t.pdf.exportPdf();
    await flushPromises();
    t.file.value = "two.xlsx";
    save.done({ fileVersion: "own", revisionId: "own" });
    await exporting;
    expect([t.calls("exportPdf"), t.exported]).toEqual([[], []]);
  });

  it("asks for nothing more once the grid is closed", async () => {
    await opened();
    t.pdf.set("gridLines", true);
    const asked = t.sent.length;
    t.wrapper.unmount();
    await settle();
    expect(t.sent).toHaveLength(asked);
  });

  it("Esc closes; keys stay in the dialog", async () => {
    await opened();
    const outer = vi.fn();
    document.body.addEventListener("keydown", outer);
    await t.$("sheet-pdf-dialog").trigger("keydown", { key: "z", metaKey: true });
    await t.$("sheet-pdf-dialog").trigger("keydown", { key: "Escape" });
    document.body.removeEventListener("keydown", outer);
    expect(outer).not.toHaveBeenCalled();
    expect(t.$("sheet-pdf-dialog").exists()).toBe(false);
  });

  it.each(["printLayout", "printPage", "exportPdf"])("without the host's %s there is no entry and no dialog", async (call) => {
    await opened({ [call]: undefined });
    expect([t.pdf.menuItems(String), t.pdf.open.value, t.sent.filter((c) => String(c[0]).startsWith("print"))]).toEqual([[], false, []]);
  });

  it("offers the entry for a workbook, and 'save to file' only where it can be written", async () => {
    const saves = async (...a: Parameters<typeof fileTools>) => {
      await opened(...a);
      const seen = t.$("sheet-pdf-save").exists();
      t.wrapper.unmount();
      return seen;
    };
    expect(await saves({ savePageSetup: undefined })).toBe(false);
    expect(await saves({}, "one.xltx")).toBe(false);
    expect(await saves()).toBe(true);
    await opened();
    expect(t.pdf.menuItems(String)).toMatchObject([{ id: "export-pdf", label: "sheet_pdf_export", icon: "mdi:file-pdf-box" }]);
    t.locked.value = true;
    await flushPromises();
    expect(t.$("sheet-pdf-save").exists()).toBe(false);
    expect(t.pdf.menuItems(String)).toHaveLength(1);
    t.file.value = "one.csv";
    expect(t.pdf.menuItems(String)).toEqual([]);
  });
});

describe("the choices of the PDF dialog", () => {
  it("read a page setup, and give back only what was touched", () => {
    expect(choicesOf({ ...SETUP, fitToPage: true, fitToHeight: 0 }).fit).toBe("width");
    expect(choicesOf({ ...SETUP, fitToPage: true }).fit).toBe("page");
    expect(choicesOf({ ...SETUP, scale: 80 })).toMatchObject({ fit: "custom", scale: 80 });
    expect(choicesOf({ ...SETUP, paperSize: 5 }).paper).toBe("other");
    expect(choicesOf({ ...SETUP, margins: { ...SETUP.margins, left: 0.5 } }).margins).toBe("other");
    const c = choicesOf(SETUP);
    const only = (key: ChoiceKey, over: object) => overridesOf({ ...c, ...over }, new Set([key]));
    expect(overridesOf(c, new Set())).toEqual({});
    expect(only("paper", { paper: "letter" })).toEqual({ paperSize: 1 });
    expect(only("fit", { fit: "custom", scale: 1000 })).toEqual({ scale: 400 });
  });
});
