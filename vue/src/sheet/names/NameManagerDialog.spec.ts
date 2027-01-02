// @vitest-environment jsdom
// The name manager: what it lists, and what its buttons and its form write.
import type { NameItem } from "amba-office-render";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createApp, nextTick, ref, shallowRef, type App } from "vue";
import type { NameManagerPort } from "./nameManager";
import NameManagerDialog from "./NameManagerDialog.vue";

let app: App | undefined;
afterEach(() => {
  app?.unmount();
  document.body.innerHTML = "";
});

const NAMES: NameItem[] = [
  { name: "Rate", sheet: null, refersTo: "=0.1", target: null },
  { name: "Sales", sheet: "Data", refersTo: "=Data!$B$2:$B$5", target: { sheet: "Data", range: "B2:B5" } },
];
async function open(names: NameItem[], written = true) {
  const port = {
    open: ref(true), names: shallowRef(names), failed: ref(false), sheets: () => ["Data", "Plan"], sheet: () => "Data", selected: () => "=Data!$A$1",
    change: vi.fn<NameManagerPort["change"]>(async () => written), go: vi.fn(), close: vi.fn(),
  } satisfies NameManagerPort;
  app = createApp(NameManagerDialog, { names: port });
  app.mount(document.body.appendChild(document.createElement("div")));
  await nextTick();
  return port;
}
const all = (id: string) => [...document.querySelectorAll<HTMLButtonElement>(`[data-testid="canvas-nm-${id}"]`)];
const one = (id: string) => all(id)[0] as unknown as HTMLInputElement;
const press = async (id: string, i = 0) => {
  all(id)[i].click();
  await nextTick();
  await nextTick();
};
const set = async (id: string, value: string) => {
  one(id).value = value;
  one(id).dispatchEvent(new Event("input"));
  await nextTick();
};

describe("the name manager", () => {
  it("lists the names; one without cells has nowhere to go", async () => {
    const port = await open(NAMES);
    expect(all("item").map((e) => e.dataset.name)).toEqual(["Rate", "Sales"]);
    expect(all("go").map((e) => e.disabled)).toEqual([true, false]);
    await press("delete", 1);
    expect(port.change).toHaveBeenCalledWith({ change: "delete", name: "Sales", sheet: "Data" });
    await press("go", 1);
    expect(port.go).toHaveBeenCalledWith(NAMES[1]);
    expect(port.close).toHaveBeenCalled();
  });

  it("gives the selected cells a name", async () => {
    const port = await open([]);
    expect(one("none")).toBeTruthy();
    await press("new");
    expect(one("refers").value).toBe("=Data!$A$1");
    await set("name", "a b");
    expect([one("ok").disabled, !!one("bad")]).toEqual([true, true]);
    await set("name", " Total ");
    await press("ok");
    expect(port.change).toHaveBeenCalledWith({ change: "add", name: "Total", sheet: null, refersTo: "=Data!$A$1", on: "Data" });
    expect(one("name")).toBeUndefined();
  });

  it("changes a name; the form stays when nothing was written, and writes nothing when nothing changed", async () => {
    const port = await open(NAMES, false);
    await press("edit");
    expect((one("scope") as unknown as HTMLSelectElement).disabled).toBe(true);
    await press("ok");
    expect(port.change).not.toHaveBeenCalled();
    await press("edit");
    await set("name", "Tax");
    await press("ok");
    expect(port.change).toHaveBeenCalledWith({ change: "edit", name: "Rate", sheet: null, to: "Tax", refersTo: "=0.1", on: "Data" });
    expect(one("name").value).toBe("Tax");
  });
});
