// Workbook tidy, headless: offered only for a bloated workbook that may be edited, run only after
// the confirm, the own-format choice and its default, the phase only while running and the
// elapsed clock, one owner edit with one undo step (undo reverts, redo tidies again with the same
// choice), the done notice; plus the rules (bytes, formats) and the bloat read's races.
import { describe, expect, it, vi } from "vitest";
import type { EditStep } from "./editHistory.js";
import type { SpreadsheetTidyInfo, SpreadsheetTidyResult } from "./editTransport.js";
import type { EditWriter } from "./pasteFlow.js";
import type { OfficeLocale } from "./numberLocale.js";
import { createWorkbookTidy, OWN_FORMAT_DEFAULT_ON, TIDY_PHASES, tidyBytes, tidyFormat, type TidyClock } from "./workbookTidy.js";

const INFO: SpreadsheetTidyInfo = { removableCells: 1200, sameFormatCells: 1000, ownFormatCells: 200, namedStyles: 40, unusedNamedStyles: 30, bloated: true };
const DONE: SpreadsheetTidyResult = { fileVersion: "v2", revisionId: "rev-1", removedCells: 1200, removedStyles: 30, bytesBefore: 3 * 1024 * 1024, bytesAfter: 200 * 1024 };

function fakeClock() {
  let t = 0;
  let tick: (() => void) | null = null;
  const stop = vi.fn(() => void (tick = null));
  const clock: TidyClock = {
    now: () => t,
    every: (_ms, fn) => {
      tick = fn;
      return stop;
    },
  };
  return { clock, stop, advance: (ms: number) => ((t += ms), tick?.()) };
}

function setup(o: { locale?: () => OfficeLocale; info?: SpreadsheetTidyInfo; file?: string; hasFile?: boolean } = {}) {
  const steps: EditStep[] = [];
  const transport = { tidyInfo: vi.fn(async () => o.info ?? INFO), tidy: vi.fn(async () => DONE), revertOwnerEdit: vi.fn(async () => ({ fileVersion: "v3", revisionId: "r" })) };
  let release: (() => void) | null = null;
  const writer: EditWriter & { send: ReturnType<typeof vi.fn> } = {
    send: vi.fn(async (call: (b: string) => Promise<{ fileVersion: string }>) => call("base")) as never,
    record: (s) => void steps.push(s),
  };
  const flags = { editable: true, readOnly: false };
  const notify = vi.fn();
  const c = fakeClock();
  const tidy = createWorkbookTidy({
    transport,
    writer,
    hasFile: () => o.hasFile ?? true,
    fileName: () => o.file ?? "desk/big.xlsx",
    sheetName: () => "S",
    editable: () => flags.editable,
    readOnly: () => flags.readOnly,
    notify,
    clock: c.clock,
    locale: o.locale,
  });
  const hold = () => writer.send.mockImplementationOnce(() => new Promise((r) => (release = () => r(null))));
  return { tidy, transport, writer, steps, flags, notify, clock: c, hold, release: () => release?.() };
}

describe("rules", () => {
  it("shows bytes as MB from 1 MB, else whole KB of at least 1", () => {
    expect(tidyBytes(3 * 1024 * 1024)).toBe("3.0 MB");
    expect(tidyBytes(1536 * 1024)).toBe("1.5 MB");
    expect(tidyBytes(200 * 1024)).toBe("200 KB");
    expect(tidyBytes(10)).toBe("1 KB");
  });

  it("tidies .xlsx and .xlsm only, and lists the phases in order", () => {
    expect(tidyFormat("a.XLSM")).toBe(true);
    expect(tidyFormat("a.xls")).toBe(false);
    expect(TIDY_PHASES).toEqual(["scanning", "removing", "verifying", "writing"]);
  });
});

describe("createWorkbookTidy", () => {
  it("is offered only for a bloated workbook that may be edited", async () => {
    const { tidy, flags } = setup();
    expect(tidy.offered()).toBe(false);
    await tidy.refresh();
    expect(tidy.offered()).toBe(true);
    flags.editable = false;
    expect(tidy.offered()).toBe(false);
    const lean = setup({ info: { ...INFO, bloated: false } });
    await lean.tidy.refresh();
    expect(lean.tidy.offered()).toBe(false);
  });

  it("reads nothing for another format or without a file, and drops a failed read", async () => {
    const xls = setup({ file: "a.xls" });
    await xls.tidy.refresh();
    expect(xls.transport.tidyInfo).not.toHaveBeenCalled();
    expect(xls.tidy.state().info).toBeNull();
    const none = setup({ hasFile: false });
    await none.tidy.refresh();
    expect(none.transport.tidyInfo).not.toHaveBeenCalled();
    const { tidy, transport } = setup();
    await tidy.refresh();
    transport.tidyInfo.mockRejectedValueOnce(new Error("no host"));
    await tidy.refresh();
    expect(tidy.state().info).toBeNull();
  });

  it("keeps only the newest bloat read", async () => {
    const { tidy, transport } = setup();
    let first!: (i: SpreadsheetTidyInfo) => void;
    transport.tidyInfo.mockImplementationOnce(() => new Promise((r) => (first = r)));
    const a = tidy.refresh();
    transport.tidyInfo.mockResolvedValueOnce({ ...INFO, bloated: false });
    await tidy.refresh();
    first(INFO);
    await a;
    expect(tidy.state().info?.bloated).toBe(false);
  });

  it("formats the counts as locale strings", async () => {
    const { tidy } = setup();
    expect(tidy.counts()).toEqual({ cells: "0", same: "0", own: "0", styles: "0" });
    await tidy.refresh();
    expect(tidy.counts()).toEqual({ cells: (1200).toLocaleString(), same: (1000).toLocaleString(), own: "200", styles: "30" });
  });

  it("asks first; own-format cells are ticked by default only when there are many", async () => {
    const { tidy, flags } = setup();
    tidy.ask();
    expect(tidy.state().confirming).toBe(false);
    await tidy.refresh();
    flags.readOnly = true;
    tidy.ask();
    expect(tidy.state().confirming).toBe(false);
    flags.readOnly = false;
    tidy.ask();
    expect(tidy.state()).toMatchObject({ confirming: true, includeOwn: false });
    tidy.cancel();
    expect(tidy.state().confirming).toBe(false);
    const many = setup({ info: { ...INFO, ownFormatCells: OWN_FORMAT_DEFAULT_ON + 1 } });
    await many.tidy.refresh();
    many.tidy.ask();
    expect(many.tidy.state().includeOwn).toBe(true);
  });

  it("writes the numbers with the signs of a person whose locale the host gives", async () => {
    const { tidy, notify } = setup({ locale: () => "vi" });
    await tidy.refresh();
    expect(tidy.counts()).toEqual({ cells: "1.200", same: "1.000", own: "200", styles: "30" });
    tidy.ask();
    await tidy.confirm();
    expect(notify).toHaveBeenCalledWith("canvas_tidy_done", { cells: "1.200", styles: "30", before: "3,0 MB", after: "200 KB" });
  });

  it("runs once confirmed: the choice goes to the host, one undo step, the done notice, the bloat read again", async () => {
    const { tidy, transport, steps, notify } = setup();
    await tidy.refresh();
    tidy.ask();
    tidy.setIncludeOwn(true);
    await tidy.confirm();
    expect(tidy.state().confirming).toBe(false);
    expect(transport.tidy).toHaveBeenCalledWith("base", true);
    expect(steps).toHaveLength(1);
    expect(steps[0]).toMatchObject({ sheet: "S", cells: [], wide: true });
    expect(notify).toHaveBeenCalledWith("canvas_tidy_done", { cells: (1200).toLocaleString(), styles: "30", before: "3.0 MB", after: "200 KB" });
    expect(transport.tidyInfo).toHaveBeenCalledTimes(2);
    expect(await steps[0].replay!("before")).toBe(true);
    expect(transport.revertOwnerEdit).toHaveBeenCalledWith("rev-1", "base");
    transport.tidy.mockResolvedValueOnce({ ...DONE, revisionId: "rev-2" });
    tidy.setIncludeOwn(false);
    expect(await steps[0].replay!("after")).toBe(true);
    expect(transport.tidy).toHaveBeenLastCalledWith("base", true);
    await steps[0].replay!("before");
    expect(transport.revertOwnerEdit).toHaveBeenLastCalledWith("rev-2", "base");
  });

  it("records nothing when the write was refused", async () => {
    const { tidy, writer, steps, notify } = setup();
    await tidy.refresh();
    writer.send.mockResolvedValueOnce(null);
    await tidy.confirm();
    expect(steps).toHaveLength(0);
    expect(notify).not.toHaveBeenCalled();
    expect(tidy.state()).toMatchObject({ running: false, phase: null });
  });

  it("shows the host's phase only while running, and the elapsed seconds", async () => {
    const { tidy, hold, release, clock } = setup();
    await tidy.refresh();
    tidy.progress("writing");
    expect(tidy.state().phase).toBeNull();
    hold();
    const running = tidy.confirm();
    expect(tidy.state()).toMatchObject({ running: true, phase: "scanning", elapsed: 0 });
    tidy.progress("removing");
    expect(tidy.state().phase).toBe("removing");
    clock.advance(2600);
    expect(tidy.state().elapsed).toBe(2);
    release();
    await running;
    expect(tidy.state()).toMatchObject({ running: false, phase: null });
    expect(clock.stop).toHaveBeenCalledTimes(1);
    tidy.progress("verifying");
    expect(tidy.state().phase).toBeNull();
  });

  it("does not ask again while running, and stops the clock when disposed", async () => {
    const { tidy, hold, clock } = setup();
    await tidy.refresh();
    hold();
    void tidy.confirm();
    tidy.ask();
    expect(tidy.state().confirming).toBe(false);
    tidy.dispose();
    expect(clock.stop).toHaveBeenCalledTimes(1);
  });

  it("announces every change", async () => {
    const { tidy } = setup();
    const seen = vi.fn();
    const off = tidy.onChange(seen);
    await tidy.refresh();
    expect(seen).toHaveBeenLastCalledWith(expect.objectContaining({ info: INFO }));
    off();
    tidy.ask();
    expect(seen).toHaveBeenCalledTimes(1);
  });
});
