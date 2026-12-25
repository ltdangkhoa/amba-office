"""Makes the encrypted files the tests of this folder's parent open.

It shares nothing with the Rust code: hashes come from Python's hashlib, AES from OpenSSL through
the `cryptography` package, and the steps are those of [MS-OFFCRYPTO] 2.3.4. The password and the
content are made up. Every random value is derived from a name, so a run gives the same bytes.

    python3 make.py          # writes *.bin next to itself, and prints the SHA-256 of each content
    python3 make.py FILE     # reads an encrypted file with nothing but this script: checks its
                             # directory, decrypts it, and prints the SHA-256 of the content

A .bin holds the two streams of the compound file: the length of EncryptionInfo (four bytes,
little endian), EncryptionInfo, EncryptedPackage. office.bin is a whole compound file with the
storages that Office writes beside them ([MS-OFFCRYPTO] 2.1 and 2.2).
"""

import base64, hashlib, hmac, io, pathlib, re, struct, sys, zipfile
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
NONE, END = 0xFFFFFFFF, 0xFFFFFFFE


def lp(text):
    b = text.encode("utf-16le")
    return struct.pack("<I", len(b)) + b + b"\0" * (-len(b) % 4)


def data_spaces():
    """What Office writes beside the two streams; it names how the package is encrypted."""
    versions = struct.pack("<6H", 1, 0, 1, 0, 1, 0)
    entry = struct.pack("<II", 1, 0) + lp("EncryptedPackage") + lp("StrongEncryptionDataSpace")
    ident = lp("{FF9A3F03-56EF-4613-BDD5-5A41C1D07246}")
    return {
        "\6DataSpaces/Version": lp("Microsoft.Container.DataSpaces") + versions,
        "\6DataSpaces/DataSpaceMap": struct.pack("<III", 8, 1, 4 + len(entry)) + entry,
        "\6DataSpaces/DataSpaceInfo/StrongEncryptionDataSpace":
            struct.pack("<II", 8, 1) + lp("StrongEncryptionTransform"),
        "\6DataSpaces/TransformInfo/StrongEncryptionTransform/\6Primary":
            struct.pack("<II", 8 + len(ident), 1) + ident
            + lp("Microsoft.Container.EncryptionTransform") + versions + struct.pack("<4I", 0, 0, 0, 4),
    }


def order(name):
    return len(name.encode("utf-16le")), name.upper()


def compound(streams):
    """A compound file of version 3 ([MS-CFB]) with `streams`, path to bytes."""
    nodes = {"": None}
    for path, data in streams.items():
        parts = path.split("/")
        for n in range(1, len(parts)):
            nodes.setdefault("/".join(parts[:n]), None)
        nodes[path] = data
    paths = list(nodes)
    parent = lambda p: p.rpartition("/")[0]
    links = {p: [NONE, NONE, NONE] for p in paths}

    def tree(kids):
        # Balanced; the colour is black for all but the last level, see below.
        if not kids:
            return NONE
        mid = len(kids) // 2
        links[kids[mid]][0], links[kids[mid]][1] = tree(kids[:mid]), tree(kids[mid + 1:])
        return paths.index(kids[mid])

    red = set()
    for p in paths:
        if nodes[p] is None:
            kids = sorted((k for k in paths[1:] if parent(k) == p), key=lambda k: order(k.rpartition("/")[2]))
            links[p][2] = tree(kids)
            level, full = [links[p][2]], (len(kids) + 1) & len(kids) == 0
            while any(i != NONE for i in level):
                last = [i for i in level if i != NONE]
                level = [k for i in last for k in links[paths[i]][:2]]
            if kids and not full and len(kids) > 1:
                red.update(last)
    fat, sectors, mini, minifat = [], [], b"", []

    def put(data):
        first, count = len(sectors), -(-len(data) // 512)
        for n in range(count):
            sectors.append(data[n * 512:n * 512 + 512].ljust(512, b"\0"))
            fat.append(first + n + 1 if n + 1 < count else END)
        return first if count else END

    starts = {}
    for p in paths:
        data = nodes[p]
        if data and len(data) >= 4096:
            starts[p] = put(data)
        elif data:
            first, count = len(minifat), -(-len(data) // 64)
            minifat += [first + n + 1 for n in range(count - 1)] + [END]
            mini += data.ljust(count * 64, b"\0")
            starts[p] = first
    starts[""] = put(mini)
    entries = b""
    for i, p in enumerate(paths):
        name = (p.rpartition("/")[2] or "Root Entry").encode("utf-16le") + b"\0\0"
        kind, start = (5, starts[p]) if not i else (1, 0) if nodes[p] is None else (2, starts.get(p, END))
        size = len(mini) if not i else len(nodes[p] or b"")
        entries += (name.ljust(64, b"\0") + struct.pack("<HBB3I", len(name), kind, i not in red, *links[p])
            + bytes(16 + 4) + bytes(16) + struct.pack("<IQ", start, size))
    blank = bytes(66) + b"\0\1" + struct.pack("<3I", NONE, NONE, NONE) + bytes(48)
    entries += blank * (-len(paths) % 4)
    minis = struct.pack("<%dI" % len(minifat), *minifat)
    minis = minis.ljust(-(-len(minis) // 512) * 512, b"\xff")
    directory, first_mini = put(entries), put(minis)
    tables = 1
    while tables * 128 < len(sectors) + tables:
        tables += 1
    where = list(range(len(sectors), len(sectors) + tables))
    fat += [0xFFFFFFFD] * tables
    fat += [NONE] * (tables * 128 - len(fat))
    head = (bytes.fromhex("d0cf11e0a1b11ae1") + bytes(16) + struct.pack("<5H", 0x3E, 3, 0xFFFE, 9, 6) + bytes(6)
        + struct.pack("<9I", 0, tables, directory, 0, 4096, first_mini, len(minis) // 512, END, 0))
    head += struct.pack("<109I", *(where + [NONE] * (109 - tables)))
    return head + b"".join(sectors) + struct.pack("<%dI" % len(fat), *fat)


def read_compound(b):
    """The streams of a compound file of version 3. Fails on a directory entry that is not as
    [MS-CFB] 2.6.1 asks."""
    words = lambda at, n: struct.unpack_from("<%dI" % n, b, at)
    sector = lambda s: b[512 + s * 512:1024 + s * 512]
    tables, first, _, cutoff, first_mini = words(44, 5)
    fat = [w for s in words(76, 109)[:tables] for w in struct.unpack("<128I", sector(s))]

    def chain(s):
        out = b""
        while s != END:
            out, s = out + sector(s), fat[s]
        return out

    directory = chain(first)
    entries = [directory[i:i + 128] for i in range(0, len(directory), 128)]
    root_start, root_size = struct.unpack_from("<IQ", entries[0], 116)
    mini = chain(root_start)[:root_size]
    minis = chain(first_mini)
    minifat = struct.unpack("<%dI" % (len(minis) // 4), minis)
    out, seen = {}, set()

    def walk(i, path):
        if i == NONE:
            return
        assert i not in seen
        seen.add(i)
        e = entries[i]
        size, kind, color, left, right, child = struct.unpack_from("<HBB3I", e, 64)
        name = e[:size - 2].decode("utf-16le")
        start, length = struct.unpack_from("<IQ", e, 116)
        assert color in (0, 1) and e[size - 2:64] == bytes(66 - size), name
        walk(left, path)
        if kind == 1:
            assert (start, length) == (0, 0), "a storage with a sector: " + name
            out[path + name + "/"] = None
            walk(child, path + name + "/")
        else:
            assert kind == 2 and child == NONE and e[80:96] == bytes(16) and e[100:116] == bytes(16), name
            if length >= cutoff:
                data = chain(start)
            else:
                data, s = b"", start
                while s != END:
                    data, s = data + mini[s * 64:s * 64 + 64], minifat[s]
            assert len(data) >= length
            out[path + name] = data[:length]
        walk(right, path)

    assert entries[0][66] == 5 and entries[0][100:108] == bytes(8)
    walk(struct.unpack_from("<I", entries[0], 76)[0], "")
    return out


def unlock(info, body):
    """The content of an agile file with PASSWORD, its checksum checked."""
    xml = info[8:].decode("utf-8")
    tag = lambda name: dict(re.findall(r'(\w+)="([^"]*)"', re.search("<%s [^>]*>" % name, xml).group()))
    data, sums, pw = tag("keyData"), tag("dataIntegrity"), tag("p:encryptedKey")
    raw = lambda t, name: base64.b64decode(t[name])
    H = lambda t, *p: hashlib.new(t["hashAlgorithm"].lower(), b"".join(p)).digest()

    def open_(key, iv, sealed):
        d = Cipher(algorithms.AES(key), modes.CBC(fit(iv, 16))).decryptor()
        return d.update(sealed) + d.finalize()

    spun = spin(pw["hashAlgorithm"].lower(), raw(pw, "saltValue"), int(pw["spinCount"]))
    of = lambda purpose, name: open_(
        fit(H(pw, spun, bytes.fromhex(purpose)), int(pw["keyBits"]) // 8), raw(pw, "saltValue"), raw(pw, name))
    check = of("fea7d2763b4b9e79", "encryptedVerifierHashInput")[:int(pw["saltSize"])]
    size = int(pw["hashSize"])
    assert H(pw, check) == of("d7aa0f6d3061344e", "encryptedVerifierHashValue")[:size], "wrong password"
    key = of("146e0be7abacd0d6", "encryptedKeyValue")[:int(data["keyBits"]) // 8]
    salt, size = raw(data, "saltValue"), int(data["hashSize"])
    iv = lambda b: H(data, salt, b)
    mac_key = open_(key, iv(bytes.fromhex("5fb2ad010cb9e1f6")), raw(sums, "encryptedHmacKey"))[:size]
    mac = open_(key, iv(bytes.fromhex("a0677f02b22c8433")), raw(sums, "encryptedHmacValue"))[:size]
    assert hmac.new(mac_key, body, data["hashAlgorithm"].lower()).digest() == mac, "the checksum"
    plain = b"".join(open_(key, iv(struct.pack("<I", n)), body[at:at + 4096])
        for n, at in enumerate(range(8, len(body), 4096)))
    return plain[:struct.unpack_from("<Q", body)[0]]


def show(path):
    streams = read_compound(pathlib.Path(path).read_bytes())
    for name, data in streams.items():
        print(repr(name), "" if data is None else len(data))
    for name, data in data_spaces().items():
        assert name not in streams or streams[name] == data, name
    content = unlock(streams["EncryptionInfo"], streams["EncryptedPackage"])
    print(len(content), hashlib.sha256(content).hexdigest())


if __name__ == "__main__" and len(sys.argv) > 1:
    show(sys.argv[1])
elif __name__ == "__main__":
    for name, (content, make) in FILES.items():
        info, body = make(name, content)
        path = pathlib.Path(__file__).with_name(name + ".bin")
        path.write_bytes(struct.pack("<I", len(info)) + info + body)
        print(name, len(content), hashlib.sha256(content).hexdigest())
    info, body = FILES["agile_sha1"][1]("office", XLSX)
    whole = compound({**data_spaces(), "EncryptionInfo": info, "EncryptedPackage": body})
    pathlib.Path(__file__).with_name("office.bin").write_bytes(whole)
    print("office", len(XLSX), hashlib.sha256(XLSX).hexdigest())
