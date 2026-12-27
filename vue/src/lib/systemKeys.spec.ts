import { afterEach, describe, expect, it, vi } from "vitest";
import { systemKeys, withSystemKeys } from "./systemKeys";

const on = (platform: string) => vi.spyOn(navigator, "platform", "get").mockReturnValue(platform);
afterEach(() => void vi.restoreAllMocks());

describe("systemKeys", () => {
  it.each([
    ["Undo (⌘Z)", "Undo (Ctrl+Z)"],
    ["⌘⇧V pastes, ⌘Enter saves", "Ctrl+Shift+V pastes, Ctrl+Enter saves"],
    ["⌥⌘M, ⌥↑", "Ctrl+Alt+M, Alt+↑"],
    ["⌘+, ⌘−, ⌘0; ⌘], ⌘[", "Ctrl++, Ctrl+−, Ctrl+0; Ctrl+], Ctrl+["],
    ["⌘⇧Z redoes", "Ctrl+Y redoes"],
    ["⌘-click, ⌘-bấm, Shift/⌘ + クリック", "Ctrl-click, Ctrl-bấm, Shift/Ctrl + クリック"],
    ["Ctrl or ⌥ switches, ⌥로", "Ctrl or Alt switches, Alt로"],
    ["⌘Zで元に戻す、⌘F: 検索", "Ctrl+Zで元に戻す、Ctrl+F: 検索"],
    ["Shift+Enter, no sign", "Shift+Enter, no sign"],
  ])("%s", (mac, other) => {
    on("MacIntel");
    expect(systemKeys(mac)).toBe(mac);
    on("Win32");
    expect(systemKeys(mac)).toBe(other);
    expect(systemKeys(other)).toBe(other);
  });

  it("covers a host's own texts, but not what the person wrote", () => {
    on("Linux x86_64");
    const port = withSystemKeys({ file: 1, t: (key: string, p?: Record<string, string | number>) => `${key} ⌘Z ${p?.name ?? ""}` });
    expect(port.t("Weg:", { name: "a" })).toBe("Weg: Ctrl+Z a");
    expect(port.t("Weg:", { name: "⌘" })).toBe("Weg: ⌘Z ⌘");
    expect(port.file).toBe(1);
  });
});
