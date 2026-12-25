// Cleaning the file over a host in memory: offered for a bloated workbook, greyed out on a locked one,
// asked first, one write with one undo step, the host's phases while it runs, and nothing for a file
// that changed or went away meanwhile.
import { flushPromises } from "@vue/test-utils";
import { afterEach, describe, expect, it } from "vitest";
import { BLOATED, fileTools } from "./sheetFileTools.testkit";
import { sheetText } from ".";

let t: ReturnType<typeof fileTools>;
async function opened(...a: Parameters<typeof fileTools>) {
  t = fileTools(...a);
  await flushPromises();
  return t;
}
const entry = () => t.tidy.menuItems(sheetText);

afterEach(() => {
  t.wrapper.unmount();
  document.body.innerHTML = "";
});

describe("cleaning the file", () => {
  it("is offered for a bloated workbook only, with the counts in its tip", async () => {
    await opened();
    expect(entry()).toMatchObject([{ id: "tidy-file", label: "Clean up file", icon: "mdi:broom", disabled: false }]);
    expect(entry()[0].hint).toContain((5020).toLocaleString());
    t.wrapper.unmount();
    await opened({ tidyInfo: async () => ({ ...BLOATED, bloated: false }) });
    expect(entry()).toEqual([]);
    t.wrapper.unmount();
    await opened({}, "one.xls");
    expect([entry(), t.calls("tidyInfo")]).toEqual([[], []]);
  });

  it.each(["tidyInfo", "tidy"])("without the host's %s it is not shown, and nothing is asked", async (call) => {
    await opened({ [call]: undefined });
    expect([entry(), t.sent]).toEqual([[], []]);
  });

  it("asks first, and writes once with one undo step", async () => {
    await opened();
    entry()[0].run!();
    await flushPromises();
    expect(t.$("canvas-tidy-same").text()).toContain((5000).toLocaleString());
    await t.$("canvas-tidy-own").setValue(true);
    expect(t.calls("tidy")).toEqual([]);
    await t.$("canvas-tidy-confirm").trigger("click");
    await flushPromises();
    expect(t.calls("tidy")).toEqual([["v0", true]]);
    expect(t.said).toEqual([["canvas_tidy_done", expect.objectContaining({ before: "2 KB", after: "1 KB" })]]);
    expect(t.editor.undoStack.value).toMatchObject([{ sheet: "Data", wide: true }]);
    await t.editor.undo();
    expect(t.calls("revertOwnerEdit")[0][0]).toBe("r1");
  });

  it("Cancel and Esc write nothing", async () => {
    await opened();
    for (const end of [() => t.$("canvas-tidy-cancel").trigger("click"), () => t.$("canvas-tidy-dialog").trigger("keydown", { key: "Escape" })]) {
      t.tidy.ask();
      await flushPromises();
      await end();
      expect(t.$("canvas-tidy-dialog").exists()).toBe(false);
    }
    expect(t.calls("tidy")).toEqual([]);
  });

  it("is greyed out while the file is read-only, gone on a file the host locks, and asks nothing on either", async () => {
    await opened();
    const lock = [
      [t.busy, [{ id: "tidy-file", disabled: true }]],
      [t.locked, []],
    ] as const;
    for (const [flag, shown] of lock) {
      flag.value = true;
      expect(t.tidy.disabled.value).toBe(true);
      expect(entry()).toMatchObject(shown);
      expect(entry()).toHaveLength(shown.length);
      t.tidy.ask();
      expect(t.tidy.confirming.value).toBe(false);
      flag.value = false;
    }
    expect(entry()[0].disabled).toBe(false);
  });

  it("shows the host's phase while it runs, and none after", async () => {
    let done!: (v: object | PromiseLike<never>) => void;
    await opened({ tidy: () => new Promise((r) => (done = r)) });
    t.tidy.progress("writing");
    expect(t.tidy.phase.value).toBeNull();
    t.tidy.ask();
    const run = t.tidy.confirm();
    await flushPromises();
    t.tidy.progress("verifying");
    await flushPromises();
    expect(t.$("canvas-tidy-progress").attributes("data-phase")).toBe("verifying");
    expect(t.$("canvas-tidy-step-removing").classes()).toContain("done");
    expect(entry()[0].disabled).toBe(true);
    t.tidy.ask();
    expect(t.tidy.confirming.value).toBe(false);
    done({ fileVersion: "own", revisionId: "own", removedCells: 1, removedStyles: 0, bytesBefore: 1, bytesAfter: 1 });
    await run;
    await flushPromises();
    expect(t.$("canvas-tidy-progress").exists()).toBe(false);
    expect([t.tidy.phase.value, entry()[0].disabled]).toEqual([null, false]);
  });

  it("is written for the sheet it was asked on, and refused after a change by someone else or in another file", async () => {
    await opened();
    t.tidy.ask();
    t.sheet.value = "Other";
    await t.tidy.confirm();
    expect(t.editor.undoStack.value[0].sheet).toBe("Data");
    for (const change of [t.outside, () => (t.file.value = "two.xlsx")]) {
      t.said.length = 0;
      t.tidy.ask();
      change();
      await flushPromises();
      await t.tidy.confirm();
      expect(t.said.map((s) => s[0])).toEqual(["canvas_edit_conflict"]);
    }
    expect(t.calls("tidy")).toHaveLength(1);
  });

  it("reads the counts again for another file, and drops the late answer of the old one", async () => {
    const answers: Array<(v: object) => void> = [];
    await opened({ tidyInfo: () => new Promise((r) => answers.push(r)) });
    t.file.value = "two.xlsx";
    await flushPromises();
    answers[1]({ ...BLOATED, bloated: false });
    answers[0](BLOATED);
    await flushPromises();
    expect(entry()).toEqual([]);
  });
});
