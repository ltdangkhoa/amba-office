// @vitest-environment jsdom
// An editor on a page that knows nothing of Vue, over a Rust side that is not there.
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { fakeContext } from "../word/word.testkit";
import type { MountedOffice } from "./mountOffice";
import { canCloseAll, error, rust, tauri, wait } from "./shellPort.testkit";

const { mountOffice } = await import("./mountOffice");

let element: HTMLElement;
let office: MountedOffice | null = null;
let [opened, closed]: string[][] = [[], []];
const by = (id: string) => element.querySelector<HTMLElement>(`[data-testid='${id}']`);
const until = (done: () => void) => vi.waitFor(done, { timeout: 5000 });

function mount(props: Parameters<typeof mountOffice>[1]) {
  return (office = mountOffice(element, { language: "en", ...props }));
}
const unmount = () => {
  office?.unmount();
  office = null;
};

beforeEach(() => {
  const { ctx } = fakeContext();
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(() => ctx as never);
  [opened, closed] = [[], []];
  element = document.body.appendChild(document.createElement("div"));
  element.textContent = "Loading …";
  rust((command, args = {}) => {
    const { path, id } = args as { path: string; id: string };
    switch (command.replace("plugin:amba-office-tauri|", "")) {
      case "open_path": {
        if (path.includes("missing")) return Promise.reject(error("not_found"));
        opened.push(path);
        return Promise.resolve({ id: path, name: path.split("/").pop(), folder: "a", format: "xlsx", readOnly: null });
      }
      case "close":
        closed.push(id);
        return Promise.resolve(true);
      case "locale":
        return Promise.resolve("en-US");
      case "has_password":
        return Promise.reject(error("closed"));
      case "tabs":
        return Promise.resolve({ sheets: [{ name: "Jan", state: "visible", tabColor: null, chart: false }], activeTab: 0 });
      case "save_copy":
        return Promise.resolve({ id: "copy", name: "Copy.xlsx", folder: "a", format: "xlsx", readOnly: null });
    }
    return undefined;
  });
});
afterEach(async () => {
  unmount();
  await wait();
  element.remove();
  vi.restoreAllMocks();
});

it("shows a file, tells its state from the first one on, and frees it when it goes", async () => {
  const states: string[] = [];
  mount({ path: "/a/One.xlsx", onState: (state, { file }) => states.push(`${state} ${file?.name ?? ""}`) });
  expect([element.textContent!.includes("Loading"), states]).toEqual([false, ["opening "]]);
  await until(() => expect(by("office-tool-tabs")).not.toBeNull());
  expect(states).toEqual(["opening ", "saved One.xlsx"]);
  office!.focus();
  expect(element.contains(document.activeElement)).toBe(true);
  expect([await office!.canClose(), await canCloseAll(), await office!.saveCopy()]).toEqual([true, true, "Copy.xlsx"]);
  unmount();
  await wait();
  expect([element.childElementCount, closed]).toEqual([0, ["copy", "/a/One.xlsx"]]);
});

it("changes what is named and keeps the rest", async () => {
  const [first, second] = [vi.fn(), vi.fn()];
  mount({ path: "/a/First.xlsx", toolbar: { sheet: { hide: ["find"] } }, onState: first });
  await until(() => expect(by("office-tool-tabs")).not.toBeNull());
  office!.update({ readOnly: true, onState: second });
  await until(() => expect(second).toHaveBeenLastCalledWith("read-only", expect.anything()));
  expect([first.mock.lastCall![0], by("studio-find")]).toEqual(["saved", null]);
  office!.update({ path: "/a/Two.xlsx", toolbar: undefined });
  await until(() => expect(second.mock.lastCall![1].file?.name).toBe("Two.xlsx"));
  await until(() => expect(by("studio-find")).not.toBeNull());
  expect([opened, second.mock.lastCall![0]]).toEqual([["/a/First.xlsx", "/a/Two.xlsx"], "read-only"]);
});

it("goes from a file to a path and back", async () => {
  const onState = vi.fn();
  const own = { id: "own", name: "Own.xlsx", folder: "a", format: "xlsx", readOnly: null };
  mount({ file: own, onState });
  const name = (is: string) => until(() => expect(onState.mock.lastCall![1].file?.name).toBe(is));
  await name("Own.xlsx");
  office!.update({ path: "/a/One.xlsx" });
  await name("One.xlsx");
  office!.update({ file: { ...own, id: "other", name: "Other.xlsx" } });
  await name("Other.xlsx");
  await until(() => expect(closed).toEqual(["own", "/a/One.xlsx"]));
});

it("says why a file does not open", async () => {
  const onError = vi.fn();
  mount({ path: "/a/missing.xlsx", onError });
  await until(() => expect(onError).toHaveBeenCalledWith({ code: "not_found", message: element.querySelector("[role=alert]")?.textContent }));
  expect([await office!.canClose(), await office!.saveCopy()]).toEqual([true, null]);
  expect(tauri.invoke.mock.calls.some(([c]) => c === "plugin:amba-office-tauri|save_copy")).toBe(false);
});
