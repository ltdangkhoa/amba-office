import vue from "@vitejs/plugin-vue";
import { defineConfig } from "vite";

export default defineConfig({
  // Also for plain.html: the package has its editors as Vue files.
  plugins: [vue()],
  build: { target: "es2022", rollupOptions: { input: ["index.html", "plain.html"] } },
});
