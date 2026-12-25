/** A zip file whose parts are stored as they are: enough for a small Office file a scenario writes out itself. */
const CRC = Uint32Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c;
});

function crc32(b: Uint8Array): number {
  let c = 0xffffffff;
  for (const x of b) c = CRC[(c ^ x) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

/** Of one header, the fields from the version needed on: no flags but UTF-8 names, stored, 1 January 1980. */
function common(crc: number, size: number, name: number): [value: number, bytes: 2 | 4][] {
  return [[20, 2], [0x0800, 2], [0, 2], [0, 2], [0x21, 2], [crc, 4], [size, 4], [size, 4], [name, 2], [0, 2]];
}

function header(fields: [value: number, bytes: 2 | 4][]): Uint8Array {
  const out = new Uint8Array(fields.reduce((n, [, b]) => n + b, 0));
  const v = new DataView(out.buffer);
  let at = 0;
  for (const [value, bytes] of fields) {
    if (bytes === 2) v.setUint16(at, value, true);
    else v.setUint32(at, value, true);
    at += bytes;
  }
  return out;
}

export function storedZip(parts: [name: string, text: string][]): Uint8Array {
  const [files, list]: Uint8Array[][] = [[], []];
  const enc = new TextEncoder();
  let at = 0;
  for (const [name, text] of parts) {
    const [n, data] = [enc.encode(name), enc.encode(text)];
    const fields = common(crc32(data), data.length, n.length);
    files.push(header([[0x04034b50, 4], ...fields]), n, data);
    list.push(header([[0x02014b50, 4], [20, 2], ...fields, [0, 2], [0, 2], [0, 2], [0, 4], [at, 4]]), n);
    at += 30 + n.length + data.length;
  }
  const size = list.reduce((sum, b) => sum + b.length, 0);
  const end = header([[0x06054b50, 4], [0, 2], [0, 2], [parts.length, 2], [parts.length, 2], [size, 4], [at, 4], [0, 2]]);
  const all = [...files, ...list, end];
  const out = new Uint8Array(all.reduce((sum, b) => sum + b.length, 0));
  let to = 0;
  for (const b of all) {
    out.set(b, to);
    to += b.length;
  }
  return out;
}

export const XML = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n';
const REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
export const relsXml = (rels: [id: string, type: string, target: string][]) =>
  `${XML}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">${rels.map(([id, type, target]) => `<Relationship Id="${id}" Type="${REL}/${type}" Target="${target}"/>`).join("")}</Relationships>`;
export const typesXml = (parts: [name: string, type: string][]) =>
  `${XML}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>${parts.map(([name, type]) => `<Override PartName="/${name}" ContentType="application/vnd.openxmlformats-officedocument.${type}+xml"/>`).join("")}</Types>`;

/** A Word file with this body and no styles. */
export function docxOf(body: string): Uint8Array {
  return storedZip([
    ["[Content_Types].xml", typesXml([["word/document.xml", "wordprocessingml.document.main"]])],
    ["_rels/.rels", relsXml([["rId1", "officeDocument", "word/document.xml"]])],
    ["word/document.xml", `${XML}<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>${body}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:document>`],
  ]);
}
