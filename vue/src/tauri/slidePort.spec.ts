// @vitest-environment jsdom
import { flushPromises, mount } from "@vue/test-utils";
import { describe, expect, it } from "vitest";
import { nextTick, toValue } from "vue";
import { error, file, notice, officeOf, t, tauri, toolbar } from "./shellPort.testkit";

const { slidePort } = await import("./slidePort");

const calls = (command: string) => tauri.invoke.mock.calls.filter(([name]) => name === command);

it("changes the toolbar as the app says for slides", () => {
  const port = slidePort(officeOf(file({ name: "Plan.pptx", format: "pptx" })), { closing: null as never, watchWrites: (writes) => writes, pick: null });
  expect(toValue(port.toolbar)).toBeUndefined();
  toolbar.value = { slides: { hide: ["textBox"] }, word: { hide: ["zoom"] } };
  expect(toValue(port.toolbar)).toEqual({ hide: ["textBox"] });
});

describe("pictures", () => {
  const port = (pick: (() => Promise<Uint8Array | null>) | null) => {
    tauri.invoke.mockResolvedValue(undefined);
    return slidePort(officeOf(file({ name: "Plan.pptx", format: "pptx" })), { closing: null as never, watchWrites: (writes) => writes, pick });
  };

  it("are not offered while the app cannot ask for one", () => {
    expect(port(null).PicturePicker).toBeNull();
  });

  it("reach the file as bytes, new or in the place of another", async () => {
    const { PicturePicker, host } = port(async () => new Uint8Array([1, 2, 3]));
    const picker = mount(PicturePicker!);
    await flushPromises();
    const [name] = picker.emitted("pick")![0] as [string];
    await host()!.insertPicture(2, name, "v1");
    await host()!.replaceImage(1, 90, name, "v1");
    expect(calls("plugin:amba-office-tauri|deck_insert_picture").map(([, args]) => args)).toEqual([
      { id: "f1", slide: 2, shapeId: null, bytes: [1, 2, 3], base: "v1" },
      { id: "f1", slide: 1, shapeId: 90, bytes: [1, 2, 3], base: "v1" },
    ]);
  });

  it("a cancelled dialog closes the picker, a failed one says so too", async () => {
    const cancelled = mount(port(async () => null).PicturePicker!);
    await flushPromises();
    expect(cancelled.emitted()).toEqual({ close: [[]] });
    const failed = mount(port(() => Promise.reject(error("read"))).PicturePicker!);
    await flushPromises();
    await nextTick();
    expect(failed.emitted()).toEqual({ close: [[]] });
    expect(notice.value?.text).toBe(t("error_read"));
  });
});
