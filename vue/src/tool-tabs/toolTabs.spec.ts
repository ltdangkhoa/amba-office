import { describe, expect, it } from "vitest";
import { arrange, grouped, type ToolCommand, type ToolTab } from "./toolTabs";

const btn = (id: string): ToolCommand => ({ kind: "button", id, icon: "mdi:x", label: id });
const tabs = (): ToolTab[] => [
  { id: "home", label: "Home", controls: grouped("home", [[btn("undo"), btn("redo")], [], [btn("bold")]]) },
  { id: "insert", label: "Insert", controls: grouped("insert", [[btn("table")]]) },
];
const seen = (r: ReturnType<typeof arrange>) => [...r.tabs.map((t) => [t.id, ...t.controls.map((c) => (c.kind === "separator" ? "|" : c.id))].join(" ")), ["end", ...r.end.map((c) => c.id)].join(" ")];

describe("the host's changes to a toolbar", () => {
  it("leaves the editor's own order when the host says nothing", () => {
    expect(seen(arrange(tabs(), [btn("find")]))).toEqual(["home undo redo | bold", "insert table", "end find"]);
  });

  it("hides commands, and a tab left empty", () => {
    expect(seen(arrange(tabs(), [btn("find")], { hide: ["bold", "table", "find", "nobody"] }))).toEqual(["home undo redo", "end"]);
  });

  it("moves a command to a tab, in front of another one, or to the right end", () => {
    const setup = { move: { table: { tab: "home", before: "redo" }, bold: { tab: "end" }, find: { tab: "insert" }, nobody: { tab: "home" } } };
    expect(seen(arrange(tabs(), [btn("find")], setup))).toEqual(["home undo table redo", "insert find", "end bold"]);
  });

  it("adds commands: at the end as a group, before another one, right of the tabs; one for a tab that is not there waits", () => {
    const add = [{ tab: "home", control: btn("x") }, { tab: "home", control: btn("y") }, { tab: "insert", before: "table", control: btn("z") }, { tab: "end", control: btn("share") }, { tab: "gone", control: btn("lost") }];
    expect(seen(arrange(tabs(), [btn("find")], { add }))).toEqual(["home undo redo | bold | x y", "insert z table", "end find share"]);
  });
});
