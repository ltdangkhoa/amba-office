/** The package's scenario in the studio, for the workbooks. */
import { encrypted } from "amba-office-qa/scenarios/bin-encrypted";
import { commands, type OfficeError } from "amba-office-vue/tauri/internal";
import { idOf } from "../host";

let attempt = 0;
export default encrypted(async (f, password) => {
  const id = await idOf(f.path);
  // The reason is the code of the refusal.
  return commands.unlock(id, password, ++attempt).catch((e: OfficeError) => Promise.reject(e.code));
});
