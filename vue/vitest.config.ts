// Standalone runs (`npx vitest run` in this directory, the public repo's CI).
import { fileURLToPath } from "node:url";
import vue from "@vitejs/plugin-vue";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [vue()],
  resolve: {
    // From source: the sibling package's `dist` is built only when it is published.
    alias: {
      "amba-office-render": fileURLToPath(new URL("../render-ts/src/index.ts", import.meta.url)),
      // The sample in `docs` imports the package by its name.
      "amba-office-vue/tauri": fileURLToPath(new URL("src/tauri/index.ts", import.meta.url)),
      "amba-office-vue/dist": fileURLToPath(new URL("dist", import.meta.url)),
    },
  },
  test: {
    environment: "jsdom",
    include: ["src/**/*.spec.ts"],
  },
});
