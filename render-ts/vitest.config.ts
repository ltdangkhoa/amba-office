// Spec runs from this directory (`npx vitest run`, `npm test`, the public repo's CI). A host
// repository that runs these specs from its own root with its own config does not load this file.
import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    environment: "jsdom",
    include: ["src/**/*.spec.ts"],
  },
});
