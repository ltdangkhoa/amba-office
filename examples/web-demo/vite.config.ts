import { fileURLToPath } from "node:url";
import vue from "@vitejs/plugin-vue";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [vue()],
  resolve: {
    alias: {
      // The package's TypeScript sources (npm installs a copy of ../../render-ts), so the demo
      // runs without building its dist/.
      "amba-office-render": fileURLToPath(new URL("./node_modules/amba-office-render/src/index.ts", import.meta.url)),
    },
    // One copy of Vue and Reka UI for the demo and amba-office-vue.
    dedupe: ["vue", "reka-ui"],
  },
});
