"""Makes the encrypted files the tests of this folder's parent open.

It shares nothing with the Rust code: hashes come from Python's hashlib, AES from OpenSSL through
the `cryptography` package, and the steps are those of [MS-OFFCRYPTO] 2.3.4. The password and the
content are made up. Every random value is derived from a name, so a run gives the same bytes.

    python3 make.py    # writes *.bin next to itself, and prints the SHA-256 of each content

A .bin holds the two streams of the compound file: the length of EncryptionInfo (four bytes,
little endian), EncryptionInfo, EncryptedPackage.
"""

import base64, hashlib, hmac, io, pathlib, struct, zipfile
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes

PASSWORD = "Mật khẩu 12"
MAIN = "http://schemas.openxmlformats.org/%s/2006/main"
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
HEAD = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'


def rnd(name, n):
    return hashlib.shake_256(name.encode()).digest(n)


def package(kind, parts, filler=0):
    out = io.BytesIO()
    main, ctype = {
        "docx": ("word/document.xml", "wordprocessingml.document"),
        "xlsx": ("xl/workbook.xml", "spreadsheetml.sheet"),
    }[kind]
    types = [(main, ctype + ".main")]
    if kind == "xlsx":
        types.append(("xl/worksheets/sheet1.xml", "spreadsheetml.worksheet"))
    over = "".join(
        '<Override PartName="/%s" ContentType="application/vnd.openxmlformats-officedocument.%s+xml"/>' % t
        for t in types
    )
    parts = {
        "[Content_Types].xml": '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/><Default Extension="bin" ContentType="application/octet-stream"/>'
        + over + "</Types>",
        "_rels/.rels": '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="rId1" Type="%s/officeDocument" Target="%s"/></Relationships>' % (REL, main),
        **parts,
    }
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for name, text in parts.items():
            z.writestr(zipfile.ZipInfo(name), HEAD + text, zipfile.ZIP_DEFLATED)
        if filler:
            # So that the content has more than one segment of 4096 bytes.
            z.writestr(zipfile.ZipInfo("filler.bin"), rnd("filler", filler), zipfile.ZIP_STORED)
    return out.getvalue()


DOCX = package("docx", {
    "word/document.xml": '<w:document xmlns:w="%s"><w:body><w:p><w:r><w:t>Behind a password</w:t></w:r></w:p>'
    "</w:body></w:document>" % (MAIN % "wordprocessingml"),
}, filler=9000)
XLSX = package("xlsx", {
    "xl/workbook.xml": '<workbook xmlns="%s" xmlns:r="%s"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets></workbook>'
    % (MAIN % "spreadsheetml", REL),
    "xl/_rels/workbook.xml.rels": '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
    '<Relationship Id="rId1" Type="%s/worksheet" Target="worksheets/sheet1.xml"/></Relationships>' % REL,
    "xl/worksheets/sheet1.xml": '<worksheet xmlns="%s"><sheetData><row r="1"><c r="A1"><v>42</v></c></row></sheetData></worksheet>'
    % (MAIN % "spreadsheetml"),
})


def aes(key, mode, data):
    data += b"\0" * (-len(data) % 16)
    e = Cipher(algorithms.AES(key), mode).encryptor()
    return e.update(data) + e.finalize()


def fit(b, n):
    return (b + b"\x36" * n)[:n]


def b64(b):
    return base64.b64encode(b).decode()


def spin(h, salt, rounds):
    x = hashlib.new(h, salt + PASSWORD.encode("utf-16le")).digest()
    for i in range(rounds):
        x = hashlib.new(h, struct.pack("<I", i) + x).digest()
    return x


def agile(name, plain, pw_hash, pw_bits, pw_salt, hash_, bits, salt, rounds):
    ps, ks = rnd(name + " password salt", pw_salt), rnd(name + " content salt", salt)
    H = lambda h, *p: hashlib.new(h, b"".join(p)).digest()
    spun = spin(pw_hash, ps, rounds)
    pw = lambda purpose, data: aes(
        fit(H(pw_hash, spun, bytes.fromhex(purpose)), pw_bits // 8), modes.CBC(fit(ps, 16)), data)
    key, verifier = rnd(name + " key", bits // 8), rnd(name + " verifier", pw_salt)
    body = struct.pack("<Q", len(plain)) + b"".join(
        aes(key, modes.CBC(fit(H(hash_, ks, struct.pack("<I", n)), 16)), plain[at:at + 4096])
        for n, at in enumerate(range(0, len(plain), 4096)))
    size, pw_size = hashlib.new(hash_).digest_size, hashlib.new(pw_hash).digest_size
    mac_key = rnd(name + " hmac", size)
    mac = lambda purpose, data: aes(key, modes.CBC(fit(H(hash_, ks, bytes.fromhex(purpose)), 16)), data)
    how = 'saltSize="%d" blockSize="16" keyBits="%d" hashSize="%d" cipherAlgorithm="AES" cipherChaining="ChainingModeCBC" hashAlgorithm="%s" saltValue="%s"'
    ns = "http://schemas.microsoft.com/office/2006/"
    xml = (HEAD.replace("\n", "\r\n")
        + '<encryption xmlns="%sencryption" xmlns:p="%skeyEncryptor/password"><keyData ' % (ns, ns)
        + how % (salt, bits, size, hash_.upper(), b64(ks))
        + '/><dataIntegrity encryptedHmacKey="%s" encryptedHmacValue="%s"/>' % (
            b64(mac("5fb2ad010cb9e1f6", mac_key)),
            b64(mac("a0677f02b22c8433", hmac.new(mac_key, body, hash_).digest())))
        + '<keyEncryptors><keyEncryptor uri="%skeyEncryptor/password"><p:encryptedKey spinCount="%d" ' % (ns, rounds)
        + how % (pw_salt, pw_bits, pw_size, pw_hash.upper(), b64(ps))
        + ' encryptedVerifierHashInput="%s" encryptedVerifierHashValue="%s" encryptedKeyValue="%s"/>' % (
            b64(pw("fea7d2763b4b9e79", verifier)),
            b64(pw("d7aa0f6d3061344e", H(pw_hash, verifier))),
            b64(pw("146e0be7abacd0d6", key)))
        + "</keyEncryptor></keyEncryptors></encryption>")
    return struct.pack("<HHI", 4, 4, 0x40) + xml.encode(), body


def standard(name, plain, bits):
    salt, verifier = rnd(name + " salt", 16), rnd(name + " verifier", 16)
    last = hashlib.sha1(spin("sha1", salt, 50000) + b"\0" * 4).digest().ljust(64, b"\0")
    key = b"".join(hashlib.sha1(bytes(x ^ b for b in last)).digest() for x in (0x36, 0x5C))[:bits // 8]
    csp = "Microsoft Enhanced RSA and AES Cryptographic Provider\0".encode("utf-16le")
    head = struct.pack("<8I", 0x24, 0, {128: 0x660E, 192: 0x660F, 256: 0x6610}[bits], 0x8004, bits, 0x18, 0, 0) + csp
    info = (struct.pack("<HHII", 4, 2, 0x24, len(head)) + head + struct.pack("<I", 16) + salt
        + aes(key, modes.ECB(), verifier) + struct.pack("<I", 20)
        + aes(key, modes.ECB(), hashlib.sha1(verifier).digest()))
    return info, struct.pack("<Q", len(plain)) + aes(key, modes.ECB(), plain)


FILES = {
    "agile_sha512": (DOCX, lambda n, c: agile(n, c, "sha512", 256, 16, "sha512", 256, 16, 100000)),
    "agile_sha1": (XLSX, lambda n, c: agile(n, c, "sha1", 128, 16, "sha1", 128, 16, 1000)),
    # Other hashes, keys and salts for the password than for the content.
    "agile_mixed": (XLSX, lambda n, c: agile(n, c, "sha384", 256, 20, "sha256", 192, 8, 1000)),
    "standard_128": (XLSX, lambda n, c: standard(n, c, 128)),
    "standard_256": (XLSX, lambda n, c: standard(n, c, 256)),
}
if __name__ == "__main__":
    for name, (content, make) in FILES.items():
        info, body = make(name, content)
        path = pathlib.Path(__file__).with_name(name + ".bin")
        path.write_bytes(struct.pack("<I", len(info)) + info + body)
        print(name, len(content), hashlib.sha256(content).hexdigest())
