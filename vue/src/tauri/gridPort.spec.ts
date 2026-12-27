import type { SheetComplete } from "../sheet";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { computed } from "vue";
import { gridPort as portOf, zoomStore } from "./gridPort";
import type { Office } from "./office";
import { wordsOf } from "./words";

const tauri = vi.hoisted(() => ({
  invoke: vi.fn(),
  heard: new Map<string, (e: { payload: unknown }) => void>(),
  targets: new Set<unknown>(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: tauri.invoke }));
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: () => ({ label: "main" }) }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (name: string, cb: (e: { payload: unknown }) => void, options?: { target: unknown }) => {
    tauri.heard.set(name, cb);
    tauri.targets.add(options?.target);
    return () => {};
  },
}));

/** Node's own `localStorage` is not usable in tests. */
const storage = new Map<string, string>();
vi.stubGlobal("localStorage", {
  getItem: (key: string) => storage.get(key) ?? null,
  setItem: (key: string, value: string) => void storage.set(key, value),
});

const { listenForSheets } = await import("./commands");

const file = { id: "f1", name: "Book.xlsx", folder: "Desk" };
const gridPort = (f: typeof file) => portOf({ ...wordsOf(computed(() => ({}))), file: f } as unknown as Office);
const complete = (id: string) => ({ id, sheetIndex: 0, fileVersion: "1:2", layout: null, error: "no" });

beforeEach(() => {
  tauri.invoke.mockReset();
  storage.clear();
});

describe("gridPort", () => {
  it("asks for a tile by the file's id, with the area alone", async () => {
    const bytes = new ArrayBuffer(4);
    tauri.invoke.mockResolvedValue(bytes);
    const area = { row: 1, col: 2, rows: 3, cols: 4, extra: true };
    expect(await gridPort(file).source()!.tile("Data", area, "vi")).toBe(bytes);
    expect(tauri.invoke).toHaveBeenCalledWith("plugin:amba-office-tauri|tile", { id: "f1", sheet: "Data", area: { row: 1, col: 2, rows: 3, cols: 4 }, locale: "vi" });
  });

  it("asks for a tile of a version", async () => {
    const bytes = new ArrayBuffer(44);
    tauri.invoke.mockResolvedValueOnce(bytes);
    const area = { row: 1, col: 2, rows: 3, cols: 4 };
    const { tile } = gridPort(file).source()!;
    await expect(tile("Data", area, "vi", "1:1")).resolves.toBe(bytes);
    expect(tauri.invoke).toHaveBeenCalledWith("plugin:amba-office-tauri|tile", { id: "f1", sheet: "Data", area, locale: "vi", version: "1:1" });
    tauri.invoke.mockRejectedValueOnce({ kind: "invalid", code: "password", message: "raw", currentVersion: null });
    await expect(tile("Data", area, "vi", "1:1")).rejects.toThrow("This file has a password.");
  });

  it("hands the drawings on in the renderer's shape", async () => {
    tauri.invoke.mockResolvedValue({ charts: [{ id: 7, name: "Chart", list: "QUJD" }] });
    const { drawings } = await gridPort(file).source()!.drawings(null, "en");
    expect(drawings).toEqual([{ id: 7, name: "Chart", kind: "chart", ambd: "QUJD" }]);
  });

  it("fails with a text to show", async () => {
    tauri.invoke.mockRejectedValue({ kind: "invalid", code: "password", message: "raw", currentVersion: null });
    await expect(gridPort(file).source()!.layout(null)).rejects.toThrow("This file has a password.");
  });

  it("hears the whole read of its own file only, until it stops", async () => {
    await listenForSheets();
    // What is said to this window, not what is said to any.
    expect([...tauri.targets]).toEqual(["main"]);
    const got: SheetComplete[] = [];
    const stop = await gridPort(file).onSheetComplete((e) => got.push(e));
    const send = (id: string) => tauri.heard.get("amba-office://sheet-complete")!({ payload: complete(id) });
    send("f2");
    expect(got).toHaveLength(0);
    send("f1");
    expect(got).toHaveLength(1);
    stop();
    send("f1");
    expect(got).toHaveLength(1);
  });
});

it("a zoom belongs to the file's name and folder", () => {
  const store = zoomStore({ name: "a.xlsx", folder: "Docs" }, "app");
  expect(store.load()).toBeNull();
  store.save(1.5);
  expect(zoomStore({ name: "a.xlsx", folder: "Docs" }, "app").load()).toBe(1.5);
  expect(zoomStore({ name: "a.xlsx", folder: "Other" }, "app").load()).toBeNull();
  expect(zoomStore({ name: "a.xlsx", folder: "Docs" }, "another").load()).toBeNull();
});
