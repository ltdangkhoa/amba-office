// Standalone runs (`npx vitest run` in this directory, the public repo's CI). The AMBA
// repository runs these specs from its root with its own config, which does not load this file.
import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    environment: "jsdom",
    include: ["src/**/*.spec.ts"],
  },
});
