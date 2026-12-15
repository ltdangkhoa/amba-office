//! Tiny TrueType fonts built in memory for tests: a named family covering a few characters
//! (one square glyph each) with a chosen `OS/2` `fsType`, and collections (`.ttc`) of them.
//! They stand in for installed CJK faces without committing any font file.

/// A font of family `family` with one glyph per character of `chars` (glyph i + 1 for the
/// i-th character), `fsType` `fs_type` and weight 400.
pub(crate) fn font(family: &str, chars: &str, fs_type: u16) -> Vec<u8> {
    let chars: Vec<char> = chars.chars().collect();
    let n = chars.len() as u16 + 1;
    let mut glyf = Vec::new();
    let mut loca = vec![0u32];
    for i in 0..n {
        if i > 0 {
            // One closed square, inset by an amount that differs per glyph.
            let inset = 50 + (i as i16 % 7) * 20;
            let (x0, y0, x1, y1) = (inset, 0i16, 1000 - inset, 800 - inset);
            for v in [1i16, x0, y0, x1, y1] {
                glyf.extend_from_slice(&v.to_be_bytes());
            }
            glyf.extend_from_slice(&3u16.to_be_bytes()); // end point of the contour
            glyf.extend_from_slice(&0u16.to_be_bytes()); // no instructions
            glyf.extend_from_slice(&[1, 1, 1, 1]); // on-curve, 16-bit deltas
            for d in [x0, x1 - x0, 0, x0 - x1] {
                glyf.extend_from_slice(&d.to_be_bytes());
            }
            for d in [y0, 0, y1 - y0, 0] {
                glyf.extend_from_slice(&d.to_be_bytes());
            }
            while glyf.len() % 4 != 0 {
                glyf.push(0);
            }
        }
        loca.push(glyf.len() as u32);
    }
    let loca: Vec<u8> = loca.iter().flat_map(|o| o.to_be_bytes()).collect();

    let mut head = Vec::new();
    head.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // version
    head.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // fontRevision
    head.extend_from_slice(&0u32.to_be_bytes()); // checksumAdjustment
    head.extend_from_slice(&0x5F0F_3CF5u32.to_be_bytes());
    head.extend_from_slice(&0x000Bu16.to_be_bytes()); // flags
    head.extend_from_slice(&1000u16.to_be_bytes()); // unitsPerEm
    head.extend_from_slice(&[0; 16]); // created, modified
    for v in [0i16, -120, 1000, 880] {
        head.extend_from_slice(&v.to_be_bytes());
    }
    head.extend_from_slice(&0u16.to_be_bytes()); // macStyle
    head.extend_from_slice(&8u16.to_be_bytes()); // lowestRecPPEM
    head.extend_from_slice(&2i16.to_be_bytes()); // fontDirectionHint
    head.extend_from_slice(&1i16.to_be_bytes()); // long loca
    head.extend_from_slice(&0i16.to_be_bytes());

    let mut hhea = Vec::new();
    hhea.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    for v in [880i16, -120, 0] {
        hhea.extend_from_slice(&v.to_be_bytes());
    }
    hhea.extend_from_slice(&1000u16.to_be_bytes()); // advanceWidthMax
    for v in [50i16, 50, 950, 1, 0, 0, 0, 0, 0, 0, 0] {
        hhea.extend_from_slice(&v.to_be_bytes());
    }
    hhea.extend_from_slice(&n.to_be_bytes()); // numberOfHMetrics

    let mut maxp = Vec::new();
    maxp.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    maxp.extend_from_slice(&n.to_be_bytes());
    for v in [4u16, 1, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0] {
        maxp.extend_from_slice(&v.to_be_bytes());
    }

    let mut hmtx = Vec::new();
    for _ in 0..n {
        hmtx.extend_from_slice(&1000u16.to_be_bytes());
        hmtx.extend_from_slice(&50i16.to_be_bytes());
    }

    // cmap: one format 12 subtable (Windows, full Unicode).
    let mut sorted: Vec<(usize, &char)> = chars.iter().enumerate().collect();
    sorted.sort_by_key(|(_, c)| **c);
    let mut groups = Vec::new();
    for (i, c) in sorted {
        for v in [*c as u32, *c as u32, i as u32 + 1] {
            groups.extend_from_slice(&v.to_be_bytes());
        }
    }
    let mut cmap = Vec::new();
    cmap.extend_from_slice(&0u16.to_be_bytes());
    cmap.extend_from_slice(&1u16.to_be_bytes());
    cmap.extend_from_slice(&3u16.to_be_bytes());
    cmap.extend_from_slice(&10u16.to_be_bytes());
    cmap.extend_from_slice(&12u32.to_be_bytes()); // subtable offset
    cmap.extend_from_slice(&12u16.to_be_bytes());
    cmap.extend_from_slice(&0u16.to_be_bytes());
    cmap.extend_from_slice(&(16 + groups.len() as u32).to_be_bytes());
    cmap.extend_from_slice(&0u32.to_be_bytes());
    cmap.extend_from_slice(&(chars.len() as u32).to_be_bytes());
    cmap.extend_from_slice(&groups);

    let ps: String = family
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    let names = [
        (1u16, family.to_string()),
        (2, "Regular".to_string()),
        (4, format!("{family} Regular")),
        (6, format!("{ps}-Regular")),
    ];
    let mut strings = Vec::new();
    let mut records = Vec::new();
    for (id, text) in &names {
        let bytes: Vec<u8> = text.encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
        for v in [
            3u16,
            1,
            0x409,
            *id,
            bytes.len() as u16,
            strings.len() as u16,
        ] {
            records.extend_from_slice(&v.to_be_bytes());
        }
        strings.extend_from_slice(&bytes);
    }
    let mut name = Vec::new();
    name.extend_from_slice(&0u16.to_be_bytes());
    name.extend_from_slice(&(names.len() as u16).to_be_bytes());
    name.extend_from_slice(&(6 + records.len() as u16).to_be_bytes());
    name.extend_from_slice(&records);
    name.extend_from_slice(&strings);

    let mut os2 = Vec::new();
    for v in [4u16, 1000, 400, 5, fs_type] {
        os2.extend_from_slice(&v.to_be_bytes());
    }
    for v in [650i16, 600, 0, 75, 650, 600, 0, 350, 50, 250, 0] {
        os2.extend_from_slice(&v.to_be_bytes());
    }
    os2.extend_from_slice(&[0; 10]); // panose
    os2.extend_from_slice(&[0; 16]); // unicode ranges
    os2.extend_from_slice(b"TEST");
    os2.extend_from_slice(&0x0040u16.to_be_bytes()); // fsSelection: regular
    let first = chars
        .iter()
        .map(|c| (*c as u32).min(0xFFFF))
        .min()
        .unwrap_or(0) as u16;
    let last = chars
        .iter()
        .map(|c| (*c as u32).min(0xFFFF))
        .max()
        .unwrap_or(0) as u16;
    os2.extend_from_slice(&first.to_be_bytes());
    os2.extend_from_slice(&last.to_be_bytes());
    for v in [880i16, -120, 0] {
        os2.extend_from_slice(&v.to_be_bytes());
    }
    os2.extend_from_slice(&880u16.to_be_bytes());
    os2.extend_from_slice(&120u16.to_be_bytes());
    os2.extend_from_slice(&[0; 8]); // code page ranges
    for v in [500i16, 700, 0, 32, 1] {
        os2.extend_from_slice(&v.to_be_bytes());
    }

    let mut post = Vec::new();
    post.extend_from_slice(&0x0003_0000u32.to_be_bytes());
    post.extend_from_slice(&0u32.to_be_bytes());
    post.extend_from_slice(&(-100i16).to_be_bytes());
    post.extend_from_slice(&50i16.to_be_bytes());
    post.extend_from_slice(&[0; 20]);

    sfnt(&[
        (*b"OS/2", os2),
        (*b"cmap", cmap),
        (*b"glyf", glyf),
        (*b"head", head),
        (*b"hhea", hhea),
        (*b"hmtx", hmtx),
        (*b"loca", loca),
        (*b"maxp", maxp),
        (*b"name", name),
        (*b"post", post),
    ])
}

fn checksum(data: &[u8]) -> u32 {
    data.chunks(4).fold(0u32, |acc, c| {
        let mut b = [0u8; 4];
        b[..c.len()].copy_from_slice(c);
        acc.wrapping_add(u32::from_be_bytes(b))
    })
}

/// An sfnt with `tables` (sorted by tag), each 4-byte aligned.
fn sfnt(tables: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let num = tables.len() as u16;
    let mut out = Vec::new();
    out.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    let pow = 1u16 << (15 - num.leading_zeros() as u16);
    for v in [
        num,
        pow * 16,
        pow.trailing_zeros() as u16,
        num * 16 - pow * 16,
    ] {
        out.extend_from_slice(&v.to_be_bytes());
    }
    let mut offset = 12 + 16 * tables.len();
    let mut body = Vec::new();
    for (tag, data) in tables {
        out.extend_from_slice(tag);
        out.extend_from_slice(&checksum(data).to_be_bytes());
        out.extend_from_slice(&(offset as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        body.extend_from_slice(data);
        while body.len() % 4 != 0 {
            body.push(0);
        }
        offset = 12 + 16 * tables.len() + body.len();
    }
    out.extend_from_slice(&body);
    out
}

/// A font collection (`ttcf` 1.0) of `fonts`: each font is copied after the header with its
/// table offsets moved by its position in the file.
#[cfg_attr(not(feature = "fallback-fonts"), allow(dead_code))]
pub(crate) fn collection(fonts: &[Vec<u8>]) -> Vec<u8> {
    let header = 12 + 4 * fonts.len();
    let mut out = Vec::new();
    out.extend_from_slice(b"ttcf");
    out.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    out.extend_from_slice(&(fonts.len() as u32).to_be_bytes());
    let mut at = header;
    let mut body = Vec::new();
    for f in fonts {
        out.extend_from_slice(&(at as u32).to_be_bytes());
        let mut f = f.clone();
        let num = u16::from_be_bytes([f[4], f[5]]) as usize;
        for t in 0..num {
            let o = 12 + 16 * t + 8;
            let old = u32::from_be_bytes([f[o], f[o + 1], f[o + 2], f[o + 3]]);
            f[o..o + 4].copy_from_slice(&(old + at as u32).to_be_bytes());
        }
        body.extend_from_slice(&f);
        at = header + body.len();
    }
    out.extend_from_slice(&body);
    out
}
