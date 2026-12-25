import { afterEach, describe, expect, it, vi } from "vitest";
import { mount } from "@vue/test-utils";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { getFallbackIcon, Icon, isRegisteredIcon, registerIconCollections, resolveIconName } from ".";

const HOST_ICONS = {
  prefix: "test",
  width: 24,
  height: 24,
  icons: { folder: { body: '<path fill="currentColor" d="M4 4h16v16H4z"/>' } },
  aliases: { directory: { parent: "folder" } },
};

describe("offline Icon", () => {
  it("has every icon the two packages name, without a host's own set", () => {
    const sources = ["..", "../../../render-ts/src"].flatMap((folder) => {
      const root = resolve(__dirname, folder);
      return (readdirSync(root, { recursive: true }) as string[]).filter((f) => /\.(ts|vue)$/.test(f) && !/\.spec\.ts$/.test(f) && !existsSync(join(root, f.split(/[\\/]/)[0], "icons.ts"))).map((f) => readFileSync(join(root, f), "utf8"));
    });
    // A part with an `icons.ts` of its own registers those, and has its own spec for them.
    // A host adds undo and redo to the format bar itself.
    const named = new Set([...(sources.join("\n").match(/\bmdi:[a-z0-9-]+/g) ?? []), "mdi:undo", "mdi:redo"]);
    expect(named.size).toBeGreaterThan(80);
    expect([...named].filter((name) => !isRegisteredIcon(name))).toEqual([]);
  });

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
