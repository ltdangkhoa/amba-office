// @vitest-environment jsdom
import { NUMBERS_EN_US } from "amba-office-render";
import { mount } from "@vue/test-utils";
import { describe, expect, it, vi } from "vitest";
import { nextTick } from "vue";
import type { OpenFile } from "./openFile";
import { answer, copyAsXlsx, dialog, error, file, files, notice, officeOf, open, rust, t, tauri, wait } from "./shellPort.testkit";

// After the testkit, whose mocks it needs.
const { default: SheetPane } = await import("./SheetPane.vue");
const LAYOUT = { sheets: [{ name: "Jan", pages: 3, width: 595, height: 842 }], total: 3, setup: null, missingScripts: [] };
const INFO = { removableCells: 5000, sameFormatCells: 4000, ownFormatCells: 1000, namedStyles: 900, unusedNamedStyles: 890, bloated: true };
const sentTo = (command: string) => tauri.invoke.mock.calls.filter(([c]) => c === command).map(([, args]) => args);

describe("the PDF of a workbook", () => {
  const asked = async (exported: () => Promise<unknown>) => {
    rust((cmd) => {
      if (cmd === "plugin:amba-office-tauri|print_layout") return Promise.resolve(LAYOUT);
      if (cmd === "plugin:amba-office-tauri|print_page") return Promise.reject(error("print"));
      return cmd === "plugin:amba-office-tauri|export_pdf" ? exported() : undefined;
    });
    const e = await open();
    e.tools.menuItems!().find((i) => i.id === "export-pdf" || /pdf/i.test(i.id))!.run!();
    await wait(300);
    expect(e.pdf.open.value).toBe(true);
    return e;
  };

  it("goes where the save dialog said, and the notice names it", async () => {
    const e = await asked(async () => ({ name: "Report.pdf", missingScripts: [] }));
    await e.pdf.exportPdf();
    expect(sentTo("plugin:amba-office-tauri|export_pdf")).toEqual([{ id: "f1", job: { sheets: { kind: "named", names: ["Jan"] }, overrides: {}, locale: { language: "en", numbers: NUMBERS_EN_US } } }]);
    expect(notice.value).toMatchObject({ text: t("pdf_saved", { name: "Report.pdf" }), warn: false });
    expect(e.pdf.open.value).toBe(false);
  });

  it("names the scripts whose letters are empty boxes", async () => {
    const e = await asked(async () => ({ name: "Report.pdf", missingScripts: ["Arabic"] }));
    await e.pdf.exportPdf();
    expect(notice.value).toMatchObject({ text: t("pdf_missing_fonts", { name: "Report.pdf", scripts: "Arabic" }), warn: true });
  });

  it("stays open when the save dialog is given up or the file cannot be written", async () => {
    let given: () => Promise<unknown> = async () => null;
    const e = await asked(() => given());
    await e.pdf.exportPdf();
    expect([e.pdf.open.value, notice.value]).toEqual([true, null]);
    given = () => Promise.reject(error("exists", "invalid"));
    await e.pdf.exportPdf();
    expect([e.pdf.open.value, e.pdf.error.value]).toEqual([true, t("error_exists")]);
  });
});

describe("a plugin that was built without some parts", () => {
  it("without PDF output there is no entry for it", async () => {
    rust(() => undefined);
    const ids = async (leftOut?: OpenFile["leftOut"]) => {
      files.splice(0);
      return (await open(file({ leftOut }))).tools.menuItems!().map((i) => i.id);
    };
    const pdf = (all: string[]) => all.filter((id) => /pdf/i.test(id));
    expect(pdf(await ids())).toHaveLength(1);
    expect(pdf(await ids(["legacy", "encryption"]))).toHaveLength(1);
    expect(pdf(await ids(["pdf"]))).toEqual([]);
  });

  it.each(["legacy", "encryption"])("says that this app does not open the file, and asks for no password (%s)", async (part) => {
    const code = `${part}_not_in_build` as "legacy_not_in_build" | "encryption_not_in_build";
    rust((cmd) => (cmd === "plugin:amba-office-tauri|tabs" ? Promise.reject(error(code)) : undefined));
    const w = mount(SheetPane, { props: { office: officeOf(file()), shown: true }, attachTo: document.body });
    await wait();
    expect(w.find("[data-testid='office-password-prompt']").exists()).toBe(false);
    expect(w.find(".pane-state").text()).toBe(t(`error_${code}`));
    w.unmount();
  });
});

describe("cleaning a workbook", () => {
  it("is offered for a bloated one only, keeps the grid read-only meanwhile, and is one step to undo", async () => {
    let done = (_: object) => {};
    let info = { ...INFO, bloated: false };
    const state = rust((cmd) => {
      if (cmd === "plugin:amba-office-tauri|tidy_info") return Promise.resolve(info);
      if (cmd === "plugin:amba-office-tauri|undo") return Promise.resolve({ fileVersion: `v${++state.version}`, revisionId: "back", recalculated: 0 });
      if (cmd === "plugin:amba-office-tauri|tidy") return new Promise((resolve) => (done = resolve));
      return undefined;
    });
    const e = await open();
    expect(e.tidy.offered()).toBe(false);
    info = INFO;
    await e.tidy.refresh();
    expect(e.tidy.offered()).toBe(true);
    e.tidy.ask();
    e.tidy.includeOwn.value = false;
    const running = e.tidy.confirm();
    await nextTick();
    expect([e.tidy.running.value, e.shell.editor.readOnly.value]).toEqual([true, true]);
    tauri.heard.get("amba-office://tidy")!({ payload: { id: "another", phase: "writing" } });
    expect(e.tidy.phase.value).toBe("scanning");
    tauri.heard.get("amba-office://tidy")!({ payload: { id: "f1", phase: "verifying" } });
    expect(e.tidy.phase.value).toBe("verifying");
    done({ fileVersion: `v${++state.version}`, revisionId: "clean", removedCells: 4000, removedStyles: 890, bytesBefore: 9, bytesAfter: 5 });
    await running;
    expect(sentTo("plugin:amba-office-tauri|tidy")).toEqual([{ id: "f1", own: false, base: "v1" }]);
    expect(e.shell.editor.readOnly.value).toBe(false);
    expect(e.shell.editor.undoStack.value).toHaveLength(1);
    await e.shell.editor.undo();
    expect(sentTo("plugin:amba-office-tauri|undo")).toEqual([{ id: "f1", revision: "clean", base: "v2" }]);
  });
});

describe("a damaged file", () => {
  it("is said to be repaired once a save wrote it anew", async () => {
    let repaired = true;
    rust((cmd) => {
      if (cmd !== "plugin:amba-office-tauri|repaired") return undefined;
      const now = repaired;
      repaired = false;
      return Promise.resolve(now);
    });
    const e = await open(file({ name: "Old.xls", format: "xls" }));
    expect(notice.value).toBeNull();
    await e.type("5");
    await wait();
    expect(notice.value).toEqual({ text: t("file_repaired", { name: "Old.xls" }), warn: false, tip: t("file_repaired_tip") });
    notice.value = null;
    await e.type("6");
    await wait();
    expect(notice.value).toBeNull();
  });
});

describe("the .xlsx copy of an older file", () => {
  const COPY = { id: "f2", name: "Old.xlsx", folder: "Work", format: "xlsx", readOnly: null };
  const old = (over: Partial<OpenFile> = {}) => files.push(file({ name: "Old.xls", format: "xls", ...over }));

  it("opens where the file was shown", async () => {
    rust((cmd) => (cmd === "plugin:amba-office-tauri|copy_as_xlsx" ? Promise.resolve({ file: COPY, macrosDropped: false }) : undefined));
    old();
    const at = { sheet: "Feb", row: 2, col: 3 };
    await Promise.all([copyAsXlsx("f1", at), copyAsXlsx("f1", at)]);
    expect(sentTo("plugin:amba-office-tauri|copy_as_xlsx")).toHaveLength(1);
    expect(files.map((f) => [f.name, f.startAt])).toEqual([["Old.xls", undefined], ["Old.xlsx", at]]);
    expect(notice.value).toMatchObject({ text: t("copy_saved", { name: "Old.xlsx" }), warn: false });
  });

  it("warns that the macros are left out", async () => {
    rust((cmd) => (cmd === "plugin:amba-office-tauri|copy_as_xlsx" ? Promise.resolve({ file: COPY, macrosDropped: true }) : undefined));
    old();
    await copyAsXlsx("f1");
    expect(notice.value).toMatchObject({ text: t("copy_without_macros", { name: "Old.xlsx" }), warn: true });
  });

  it("asks before it leaves the password out, and writes nothing without a yes", async () => {
    rust((cmd, args) => {
      if (cmd !== "plugin:amba-office-tauri|copy_as_xlsx") return undefined;
      return (args as { unprotected: boolean }).unprotected ? Promise.resolve({ file: COPY, macrosDropped: false }) : Promise.reject(error("crypto_copy_unprotected", "invalid"));
    });
    old();
    for (const [said, sent] of [["cancel", [false]], ["confirm", [false, false, true]]] as const) {
      const copied = copyAsXlsx("f1");
      await wait();
      expect(dialog()!.textContent).toContain(t("copy_unprotected_message"));
      await answer(said);
      await copied;
      expect(sentTo("plugin:amba-office-tauri|copy_as_xlsx").map((a) => a.unprotected)).toEqual(sent);
    }
    expect(files).toHaveLength(2);
  });
});

describe("a file with a password", () => {
  const TABS = { sheets: [{ name: "Jan", state: "visible", tabColor: null, chart: false }], activeTab: 0 };

  it("asks for it, says what is wrong, and shows the sheet with the right one", async () => {
    let locked = true;
    const secret = `made-up ${Math.random()}`;
    const logs = (["log", "info", "warn", "error", "debug"] as const).map((k) => vi.spyOn(console, k).mockImplementation(() => {}));
    rust((cmd, args) => {
      if (cmd === "plugin:amba-office-tauri|tabs") return locked ? Promise.reject(error("password", "invalid")) : Promise.resolve(TABS);
      if (cmd !== "plugin:amba-office-tauri|unlock") return undefined;
      const { password } = args as { password: string };
      if (password !== secret) return Promise.reject(error("crypto_wrong_password", "invalid"));
      locked = false;
      return Promise.resolve(null);
    });
    const f = file({ name: "Locked.xls", format: "xls" });
    const w = mount(SheetPane, { props: { office: officeOf(f), shown: true }, attachTo: document.body });
    const prompt = () => w.find("[data-testid='office-password-prompt']");
    const give = async (password: string) => {
      await w.find("[data-testid='office-password-input']").setValue(password);
      await prompt().trigger("submit");
      await wait();
    };
    try {
      await wait();
      expect(prompt().exists()).toBe(true);
      await give("nope");
      expect(w.find("[data-testid='office-password-error']").exists()).toBe(true);
      expect(w.find("[data-testid='office-password-name']").text()).toBe("Locked.xls");
      await give(secret);
      expect(prompt().exists()).toBe(false);
      expect(w.find("[data-testid='sheet-tab']").text()).toBe("Jan");
      // It went to the one command that needs it, and nowhere else.
      const others = tauri.invoke.mock.calls.filter(([c]) => c !== "plugin:amba-office-tauri|unlock");
      const left = [document.documentElement.outerHTML, JSON.stringify(others), JSON.stringify([f, files, notice.value]), JSON.stringify(logs.flatMap((l) => l.mock.calls.map(String)))];
      for (const place of left) expect(place).not.toContain(secret);
    } finally {
      w.unmount();
      logs.forEach((l) => l.mockRestore());
    }
  });

  it("only says so when this type cannot be unlocked", async () => {
    rust((cmd) => (cmd === "plugin:amba-office-tauri|tabs" ? Promise.reject(error("crypto_unsupported", "invalid")) : undefined));
    const w = mount(SheetPane, { props: { office: officeOf(file()), shown: true }, attachTo: document.body });
    await wait();
    expect(w.find("[data-testid='office-password-prompt']").exists()).toBe(false);
    expect(w.find(".pane-state").text()).toBe(t("error_crypto_unsupported"));
    w.unmount();
  });
});
