import vue from "@vitejs/plugin-vue";
import { defineConfig, type UserConfig } from "vite";

const config: UserConfig = {
  plugins: [vue()],
  clearScreen: false,
  server: { port: 1450, strictPort: true },
  build: { target: "es2022" },
  resolve: {
    // One copy of each for the studio and amba-office-vue.
    dedupe: ["vue", "reka-ui"],
  },
  // scripts/pack.mjs replaces these; a pre-bundled copy would stay behind.
  optimizeDeps: { exclude: ["amba-office-render", "amba-office-vue"] },
};

export default defineConfig(config);
