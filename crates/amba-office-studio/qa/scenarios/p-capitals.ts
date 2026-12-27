/** The package's scenario in the studio: the texts are replaced one by one with the plugin's own commands. */
import type { QaDocument } from "amba-office-qa/host";
import { slideCapitals } from "amba-office-qa/scenarios/p-capitals";
import { studioHost } from "../host";
import { deckWriter } from "../others";

export default slideCapitals(async ({ abs, projectId }, find, replace) => {
  const f: QaDocument = { projectId, path: abs.split("/").slice(-2).join("/") };
  for (;;) {
    const { fileVersion, texts } = await studioHost.slideLayout!(f);
    const t = texts.find((x) => x.text.includes(find));
    if (!t) return;
    await deckWriter.setText(f, t.slide + 1, Number(t.editShape ?? t.shape), t.shapePara!, t.text.replace(find, replace), fileVersion);
  }
});
