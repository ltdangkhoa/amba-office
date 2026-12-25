import { mergeConfig } from "vite";
import { defineConfig } from "vitest/config";
import studio from "./vite.config.ts";

export default mergeConfig(
  studio,
  defineConfig({
    // The specs of the panes use a test kit of the vue package, from the repository. It must meet the
    // same copies as the installed package.
    resolve: { dedupe: ["amba-office-render"] },
    test: {
      include: [
        "{scripts,specs,src}/**/*.spec.{mjs,ts}",
        // The harness of the tests in the running app: its page side as `pack.mjs` installed it.
        "../amba-office-qa/runner/*.spec.mjs",
        "node_modules/amba-office-qa/web/**/*.spec.ts",
      ],
      exclude: [],
      environment: "jsdom",
      // They ship source, which node cannot load.
      server: { deps: { inline: [/amba-office-/] } },
    },
  }),
);
