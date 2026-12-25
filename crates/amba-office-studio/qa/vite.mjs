/** What the page server of `qa/run.mjs` does beyond the studio's own (`vite.config.ts`). */

/** Adds the test runner to the page. Nothing else imports it. */
const runner = {
  name: "studio-qa",
  config(_, { command }) {
    if (command === "build") throw new Error("AMBA_QA=1 is for the page server of qa/run.mjs, not for a build.");
  },
  transformIndexHtml: () => [
    { tag: "script", attrs: { type: "module", src: "/qa/probe.ts" }, injectTo: "head-prepend" },
    { tag: "script", attrs: { type: "module", src: "/qa/boot.ts" }, injectTo: "body" },
  ],
};

/**
 * The options that differ in a test run, from the studio's own `config`.
 * @param {import("vite").UserConfig} config
 * @param {Record<string, string | undefined>} env
 * @returns {import("vite").UserConfig}
 */
export function testRun(config, env) {
  // A folder outside of the studio, for the tests only.
  const reader = env.STUDIO_QA_PDF_READER || null;
  return {
    plugins: [...(config.plugins ?? []), runner],
    // A test run is one page load, with a cache of its own.
    server: { ...config.server, hmr: false, watch: null, ...(reader ? { fs: { allow: [".", reader] } } : {}) },
    cacheDir: env.AMBA_QA_VITE_CACHE,
    define: { __QA_RUN__: env.AMBA_QA_RUN ?? "null", __QA_PDF_READER__: JSON.stringify(reader && `/@fs/${reader.replace(/\\/g, "/").replace(/^\//, "")}`) },
    optimizeDeps: { exclude: [...(config.optimizeDeps?.exclude ?? []), "amba-office-qa"] },
  };
}
