// The grid closes, or shows another file, while a committed text is still being checked by the
// real list validation: the text is written once allowed, or the user is told.
import { NUMBERS_EN_US } from "amba-office-render";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { createListValidation, type ListConfirm, type ListConfirmAnswer, type SpreadsheetValidationList } from "amba-office-render";
import { defineComponent, h, nextTick, ref } from "vue";
import SheetEditor from "./SheetEditor.vue";
import { memoryShell, recordingContext } from "./sheetPort.testkit";
import { useSheetShell, type SheetShell } from "./useSheetShell";

let w: VueWrapper | null = null;

beforeEach(() => {
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => (queueMicrotask(() => cb(0)), 1));
  vi.stubGlobal("cancelAnimationFrame", () => {});
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(800);
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(600);
});

afterEach(() => {
  w?.unmount();
  w = null;
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function settle() {
  for (let i = 0; i < 8; i++) {
    await flushPromises();
    await nextTick();
  }
}

/** A grid whose A4 has a rule (Red) that is read only when `answer` is called. */
async function open(errorStyle: "stop" | "warning", reply: ListConfirmAnswer) {
  const sheets = [{ name: "Jan", cells: [{ row: 0, col: 0, value: "Item" }] }];
  const memory = memoryShell(sheets);
  const path = ref("one.xlsx");
  const file = { ...memory.host.file, key: () => path.value };
  const rule = { items: ["Red"], truncated: false, allowBlank: true, showErrorMessage: true, errorStyle, errorTitle: null, error: "Only Red" } as SpreadsheetValidationList;
  let read!: () => void;
  const reading = new Promise<void>((r) => (read = r));
  const alerts: string[] = [];
  let shell!: SheetShell;
  const Host = defineComponent({
    setup() {
      shell = useSheetShell({
        host: { ...memory.host, file },
        sheets: () => sheets.map((s) => ({ name: s.name })),
        emptySheet: (name) => ({ name }),
        showFormulas: () => undefined,
        context: () => Object.assign(recordingContext().ctx, { canvas: { width: 800, height: 600 } }) as never,
      });
      const validation = createListValidation({
        transport: { readValidationList: (_sheet, row) => (row === 3 ? reading.then(() => rule) : Promise.resolve(null)) },
        sheetName: () => "Jan",
        fileVersion: () => "v",
        active: () => shell.sel.active.value,
        editable: () => true,
        currentText: () => "",
        write: () => true,
        notify: () => {},
        defaultMessage: () => "",
        confirm: (a: ListConfirm) => (alerts.push(a.value), reply),
      });
      shell.attach({ validate: validation.allows, keys: { validation } });
      return () => h(SheetEditor, { shell });
    },
  });
  w = mount(Host, { attachTo: document.body });
  await settle();
  const field = w.find(".canvas-overlay textarea").element as HTMLTextAreaElement;
  shell.focusGrid();
  shell.sel.select(3, 0);
  const press = (name: string) => field.dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true }));
  const type = async (text: string) => {
    for (const c of text) {
      press(c);
      field.setRangeText(c, field.selectionStart, field.selectionEnd, "end");
      field.dispatchEvent(new InputEvent("input", { bubbles: true, data: c, inputType: "insertText" }));
    }
    await nextTick();
  };
  const enter = async () => (press("Enter"), nextTick());
  const answer = async () => (read(), settle());
  const close = () => (w!.unmount(), (w = null));
  const notice = () => {
    const n = w!.find('[data-testid="canvas-notice"]');
    return n.exists() ? n.text() : "";
  };
  return { shell, seen: memory.seen, path, alerts, type, enter, answer, close, notice };
}

describe("closing while a text is being checked", () => {
  it("an allowed text is written after the grid has closed", async () => {
    const t = await open("stop", "retry");
    await t.type("Red");
    await t.enter();
    t.close();
    await t.answer();
    expect(t.seen.edited).toEqual(["Jan!3,0=Red"]);
  });

  it("a text the rule refuses shows its alert", async () => {
    const t = await open("stop", "retry");
    await t.type("Blue");
    await t.enter();
    t.close();
    await t.answer();
    expect([t.alerts, t.seen.edited]).toEqual([["Blue"], []]);
  });

  it("a host that takes the text back (`leave`): refused without a question, and handed over", async () => {
    const t = await open("warning", "yes");
    await t.type("Blue");
    await t.enter();
    t.shell.editor.leave(true);
    t.shell.editor.leaveCheck();
    t.close();
    await t.answer();
    expect([t.alerts, t.seen.edited]).toEqual([[], []]);
    expect(t.shell.editor.owed()).toEqual([{ sheet: "Jan", row: 3, col: 0, value: "Blue", numbers: NUMBERS_EN_US }]);
  });

  it("the user had gone on: both texts are written", async () => {
    const t = await open("stop", "retry");
    await t.type("Red");
    await t.enter();
    await t.type("next");
    await t.enter();
    t.close();
    await t.answer();
    expect(t.seen.edited).toEqual(["Jan!3,0=Red", "Jan!4,0=next"]);
  });

  it("the user had gone on: the alert still comes, and its Yes writes", async () => {
    const t = await open("warning", "yes");
    await t.type("Blue");
    await t.enter();
    await t.type("next");
    await t.enter();
    t.close();
    await t.answer();
    expect(t.alerts).toEqual(["Blue"]);
    expect(t.seen.edited).toEqual(["Jan!3,0=Blue", "Jan!4,0=next"]);
  });

  it("another file is shown in the same grid: the text is said, and written to neither", async () => {
    const t = await open("stop", "retry");
    await t.type("Red");
    await t.enter();
    t.path.value = "two.xlsx";
    await settle();
    await t.answer();
    expect(t.seen.edited).toEqual([]);
    expect(t.notice()).toContain("Jan!A4: Red");
  });
});
