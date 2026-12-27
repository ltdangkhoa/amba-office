# The smallest editor in a Tauri app

An app with two windows. One opens a workbook or a deck with [`src/App.vue`](src/App.vue), the other a Word document
with [`src/plain.ts`](src/plain.ts), which has no Vue in it. Every change is saved into the file, and a window
stays open while something is not saved. The [guide](../../vue/docs/TAURI.md) explains the parts.

It needs Node 24, Rust and what [Tauri needs](https://tauri.app/start/prerequisites/). In this folder:

```sh
node pack.mjs        # packs render-ts and vue as npm would deliver them, installs those files, fills files/
npm run build        # builds the page
cargo run --manifest-path src-tauri/Cargo.toml
```

The app may open the files in `files/` and no others: `allow_folder` in [`main.rs`](src-tauri/src/main.rs) says so. They are
copies, which `pack.mjs` makes anew each time.

In an app of your own there is no `pack.mjs`: `npm install` brings the two packages, and `cargo add tauri-plugin-amba-office`
in `src-tauri` the plugin. This sample is built from the repository, so [`Cargo.toml`](src-tauri/Cargo.toml) has the plugin by its path.

`package-lock.json` has no `integrity` for the two packed files, because they change with every change of a package. When
the dependencies of `vue/` change, run `npm install --package-lock-only` here and take those two lines out again.
