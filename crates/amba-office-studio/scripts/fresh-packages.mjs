/**
 * A Vite plugin. Vite lets a window keep every file of node_modules for a year, under an address
 * that stays the same when pack.mjs replaces the packages of this repository: the window would
 * then mix old files with new ones.
 * @returns {import("vite").Plugin}
 */
export const freshPackages = () => ({
  name: "studio-fresh-packages",
  configureServer(server) {
    server.middlewares.use((req, res, next) => {
      if (req.url?.startsWith("/node_modules/amba-office-")) {
        const set = res.setHeader.bind(res);
        res.setHeader = (name, value) => set(name, name.toLowerCase() === "cache-control" ? "no-cache" : value);
      }
      next();
    });
  },
});
