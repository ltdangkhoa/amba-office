import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, it } from "vitest";
import { docxOf, storedZip } from "./storedZip";

it("another program reads the parts, and finds nothing wrong", () => {
  const dir = mkdtempSync(join(tmpdir(), "stored-zip-"));
  try {
    const file = join(dir, "a.zip");
    writeFileSync(file, storedZip([["một/hai.xml", "Tiếng Việt"], ["ba.xml", ""]]));
    const read = "import sys,zipfile;z=zipfile.ZipFile(sys.argv[1]);print(z.testzip(),z.namelist(),z.read(z.namelist()[0]).decode())";
    expect(execFileSync("python3", ["-I", "-X", "utf8", "-c", read, file], { encoding: "utf8" }).trim()).toBe("None ['một/hai.xml', 'ba.xml'] Tiếng Việt");
    writeFileSync(file, docxOf("<w:p/>"));
    expect(execFileSync("python3", ["-I", "-c", "import sys,zipfile;print(zipfile.ZipFile(sys.argv[1]).testzip())", file], { encoding: "utf8" }).trim()).toBe("None");
  } finally {
    rmSync(dir, { recursive: true });
  }
});
