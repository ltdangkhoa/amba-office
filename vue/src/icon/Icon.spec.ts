import { afterEach, describe, expect, it, vi } from "vitest";
import { mount } from "@vue/test-utils";
import { getFallbackIcon, Icon, isRegisteredIcon, registerIconCollections, resolveIconName } from ".";

const HOST_ICONS = {
  prefix: "test",
  width: 24,
  height: 24,
  icons: { folder: { body: '<path fill="currentColor" d="M4 4h16v16H4z"/>' } },
  aliases: { directory: { parent: "folder" } },
};

describe("offline Icon", () => {
  afterEach(() => vi.restoreAllMocks());

  it("renders a registered icon as an inline <svg> synchronously, without any network request", () => {
    const fetchSpy = vi.spyOn(globalThis, "fetch").mockImplementation(() => {
      throw new Error("network access is not allowed");
    });
    const wrapper = mount(Icon, { props: { icon: "mdi:help-circle-outline" }, attrs: { width: "20", class: "x" } });
    const svg = wrapper.find("svg");
    expect(svg.exists()).toBe(true);
    expect(svg.attributes("width")).toBe("20");
    expect(svg.classes()).toContain("x");
    expect(svg.html()).toContain("<path");
    expect(fetchSpy).not.toHaveBeenCalled();
  });

  it("renders the fallback icon for names that are not registered (data-driven icons)", () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    expect(isRegisteredIcon("mdi:definitely-not-registered")).toBe(false);
    expect(resolveIconName("mdi:definitely-not-registered")).toBe(getFallbackIcon());
    expect(resolveIconName(undefined)).toBe(getFallbackIcon());
    const wrapper = mount(Icon, { props: { icon: "some-pack:unknown" } });
    expect(wrapper.find("svg").exists()).toBe(true);
  });

  it("registers host collections, their aliases and a new fallback", () => {
    expect(isRegisteredIcon("test:folder")).toBe(false);
    registerIconCollections([HOST_ICONS], { fallback: "test:folder" });
    expect(isRegisteredIcon("test:folder")).toBe(true);
    expect(isRegisteredIcon("test:directory")).toBe(true);
    expect(getFallbackIcon()).toBe("test:folder");
    expect(mount(Icon, { props: { icon: "test:directory" } }).find("svg path").exists()).toBe(true);
  });
});
