import { describe, expect, it } from "vitest";
import { cn } from "./cn";

describe("cn", () => {
  it("resolves conflicts between prefixed utilities", () => {
    expect(cn("ao:bg-primary ao:px-3", "ao:bg-popover")).toBe("ao:px-3 ao:bg-popover");
  });

  it("lets a host's unprefixed utility replace the package default", () => {
    expect(cn("ao:z-50 ao:rounded-md", "z-[1200]")).toBe("ao:rounded-md z-[1200]");
    expect(cn("ao:h-5 ao:w-9", "h-6")).toBe("ao:w-9 h-6");
  });

  it("keeps plain classes and variants", () => {
    expect(cn("ao:inline-flex ao:hover:text-foreground", "agent-switch", "hover:underline")).toBe(
      "ao:inline-flex ao:hover:text-foreground agent-switch hover:underline",
    );
  });
});
