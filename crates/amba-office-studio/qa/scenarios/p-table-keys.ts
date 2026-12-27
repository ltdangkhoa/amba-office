/** The package's scenario in the studio: the other writer uses the plugin's own commands. */
import type { QaDocument } from "amba-office-qa/host";
import { tableKeys } from "amba-office-qa/scenarios/p-table-keys";
import { studioHost } from "../host";
import { deckWriter } from "../others";

export default tableKeys(async ({ abs, projectId }) => {
  const f: QaDocument = { projectId, path: abs.split("/").slice(-2).join("/") };
  const { fileVersion, texts } = await studioHost.slideLayout!(f);
  const cell = texts.find((t) => t.slide === 0 && t.cell)!;
  await deckWriter.addColumn(f, 1, Number(cell.editShape ?? cell.shape), 3, fileVersion);
});
