// The helper that presses a command opens the toolbar tab it is in first.
import { mount } from "@vue/test-utils";
import { OfficeToolTabs, type ToolTab } from "amba-office-vue";
import { expect, it } from "vitest";
import { nextTick } from "vue";
import { byTestId, click, openTabOf } from "./dom";

const tab = (id: string, command: string): ToolTab => ({ id, label: id, controls: [{ kind: "button", id: command, icon: "mdi:x", label: command }] });

it("presses a command of another tab, and one whose row is folded away", async () => {
  const w = mount(OfficeToolTabs, { props: { tabs: [tab("home", "bold"), tab("insert", "picture")] }, attachTo: document.body });
  const hidden = (id: string) => !!byTestId(id)!.closest("[hidden]");
  click(byTestId("fb-picture")!);
  await nextTick();
  expect([w.emitted("run"), hidden("fb-picture"), hidden("fb-bold")]).toEqual([[["picture", undefined]], false, true]);
  expect(openTabOf(byTestId("fb-picture")!)).toBe(false);
  await w.find("[data-testid='tool-tab-insert']").trigger("dblclick");
  expect(hidden("fb-picture")).toBe(true);
  expect(openTabOf(byTestId("fb-picture")!)).toBe(true);
  await nextTick();
  expect(hidden("fb-picture")).toBe(false);
  w.unmount();
});
