/**
 * The package's scenario in the studio. A locked file is one of the folder `sources`, as if the disk did not allow
 * writing. The studio gives each file a tab, so the one viewer that gets another file is an `OfficeEditor` over the page.
 */
import { wordFileChange, type OneView } from "amba-office-qa/scenarios/w-file-change";
import type { Scenario } from "amba-office-qa/scenario";
import { mountOffice } from "amba-office-vue/tauri";
import { commands } from "amba-office-vue/tauri/internal";
import { watch } from "vue";
import { app, debug, files } from "../../src/host/files";
import { language } from "../../src/i18n";
import { willChoose } from "../host";
import { wordWriter } from "../others";

const LOCKED = "sources";

function oneView(first: string): OneView {
  const over = document.body.appendChild(document.createElement("div"));
  over.style.cssText = "position:fixed;inset:0;z-index:50";
  const view = mountOffice(over, { language: language.value, app, debug: debug.value });
  const show = async (path: string) => {
    await willChoose([path]);
    const [file] = (await commands.openDialog()).files;
    view.update({ file, readOnly: file.folder === LOCKED });
  };
  void show(first);
  return {
    show: (path) => void show(path),
    close() {
      view.unmount();
      over.remove();
    },
  };
}

const shared = wordFileChange({ other: wordWriter, oneView: (_, f) => oneView(f.path), editCommand: "word_edit", reviewCommand: "word_edit" });

const scenario: Scenario = {
  ...shared,
  async run(h) {
    const stop = watch(() => files.length, () => files.forEach((f) => f.folder === LOCKED && (f.readOnly = "disk")), { flush: "sync" });
    try {
      await shared.run(h);
    } finally {
      stop();
    }
  },
};
export default scenario;
