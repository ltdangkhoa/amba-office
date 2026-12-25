//! A minimal `.ppt` writer for tests and QA fixtures: records, OfficeArt shapes, text atoms,
//! the persist directory and the user edit chain, in a compound file. It writes only what
//! the reader's tests need; it is not a general writer.
//!
//! `sample` is a three-slide deck: a title and bulleted body with two levels (slide 1,
//! with notes), a filled rectangle, a PNG picture and a text box with a hyperlink (slide 2,
//! with notes), and a 2×2 table plus an ellipse that links (slide 3). With `incremental`, a
//! second user edit replaces slide 2, as PowerPoint's fast save does. `sample_without_notes`
//! is the same deck with no notes pages and no notes list, as some writers save it;
//! `sample_with_title_master` has a title master, which the reader makes a second layout.

use crate::odraw::records::types as od;

pub const MASTER_ID: u32 = 0x8000_0000;
pub const PNG_W: u32 = 4;

pub fn rec(ver: u16, instance: u16, t: u16, body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(body.len() + 8);
    v.extend(((instance << 4) | ver).to_le_bytes());
    v.extend(t.to_le_bytes());
    v.extend((body.len() as u32).to_le_bytes());
    v.extend(body);
    v
}

pub fn cont(t: u16, instance: u16, kids: &[Vec<u8>]) -> Vec<u8> {
    rec(0xF, instance, t, &kids.concat())
}

fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect()
}

fn u32s(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// A paragraph run: length, level, and an encoded `TextPFException`.
pub fn pf(len: u32, level: u16, exc: &[u8]) -> Vec<u8> {
    let mut v = len.to_le_bytes().to_vec();
    v.extend(level.to_le_bytes());
    v.extend(exc);
    v
}

/// A `TextPFException` with a bullet on or off, an optional bullet character and margins.
pub fn pf_exc(bullet: Option<bool>, ch: Option<char>, margins: Option<(u16, u16)>) -> Vec<u8> {
    let mut m = 0u32;
    let mut f = Vec::new();
    if let Some(b) = bullet {
        m |= 1;
        f.extend((b as u16).to_le_bytes());
    }
    if let Some(c) = ch {
        m |= 0x80;
        f.extend((c as u16).to_le_bytes());
    }
    if let Some((l, i)) = margins {
        m |= 0x100 | 0x400;
        f.extend(l.to_le_bytes());
        f.extend(i.to_le_bytes());
    }
    let mut v = m.to_le_bytes().to_vec();
    v.extend(f);
    v
}

/// A `TextCFException`: bold, font index, size in points, colour (`ColorIndexStruct`).
pub fn cf_exc(
    bold: Option<bool>,
    font: Option<u16>,
    size: Option<u16>,
    color: Option<u32>,
) -> Vec<u8> {
    let mut m = 0u32;
    let mut f = Vec::new();
    if let Some(b) = bold {
        m |= 1;
        f.extend((b as u16).to_le_bytes());
    }
    if let Some(x) = font {
        m |= 0x1_0000;
        f.extend(x.to_le_bytes());
    }
    if let Some(s) = size {
        m |= 0x2_0000;
        f.extend(s.to_le_bytes());
    }
    if let Some(c) = color {
        m |= 0x4_0000;
        f.extend(c.to_le_bytes());
    }
    let mut v = m.to_le_bytes().to_vec();
    v.extend(f);
    v
}

/// Text atoms: header, characters (UTF-16, or Latin-1 bytes when `bytes`), and runs.
pub fn text(kind: u32, s: &str, bytes: bool, paras: &[Vec<u8>], chars: &[Vec<u8>]) -> Vec<u8> {
    let mut v = rec(0, 0, 0x0F9F, &kind.to_le_bytes());
    if bytes {
        v.extend(rec(
            0,
            0,
            0x0FA8,
            &s.chars().map(|c| c as u8).collect::<Vec<_>>(),
        ));
    } else {
        v.extend(rec(0, 0, 0x0FA0, &utf16(s)));
    }
    if !paras.is_empty() {
        let mut b = paras.concat();
        b.extend(chars.concat());
        v.extend(rec(0, 0, 0x0FA1, &b));
    }
    v
}

/// Plain runs for `s`: one paragraph run per paragraph at level 0, one default char run.
pub fn plain(kind: u32, s: &str) -> Vec<u8> {
    let n = s.encode_utf16().count() as u32 + 1;
    text(
        kind,
        s,
        false,
        &[pf(n, 0, &pf_exc(None, None, None))],
        &[[n.to_le_bytes().to_vec(), cf_exc(None, None, None, None)].concat()],
    )
}

fn interactive(link: u32) -> Vec<u8> {
    let mut atom = 0u32.to_le_bytes().to_vec();
    atom.extend(link.to_le_bytes());
    atom.extend([4, 0, 0, 0, 1, 0, 0, 0]);
    cont(0x0FF2, 0, &[rec(0, 0, 0x0FF3, &atom)])
}

/// One shape: type, id, anchor (left, top, right, bottom in master units), properties,
/// placeholder, text records, and extra client data.
pub struct Sp<'a> {
    pub spt: u16,
    pub id: u32,
    pub anchor: [i16; 4],
    pub props: &'a [(u16, u32)],
    pub placeholder: Option<(u32, u8)>,
    pub text: Vec<u8>,
    pub link: Option<u32>,
    pub child: bool,
}

impl Sp<'_> {
    pub fn new(spt: u16, id: u32, anchor: [i16; 4]) -> Sp<'static> {
        Sp {
            spt,
            id,
            anchor,
            props: &[],
            placeholder: None,
            text: Vec::new(),
            link: None,
            child: false,
        }
    }

    pub fn bytes(&self) -> Vec<u8> {
        let flags = 0xA00u32 | if self.child { 0x2 } else { 0 };
        let mut kids = vec![rec(2, self.spt, od::FSP, &u32s(&[self.id, flags]))];
        if !self.props.is_empty() {
            let mut b = Vec::new();
            for (id, v) in self.props {
                b.extend(id.to_le_bytes());
                b.extend(v.to_le_bytes());
            }
            kids.push(rec(3, self.props.len() as u16, od::FOPT, &b));
        }
        let [l, t, r, bt] = self.anchor;
        if self.child {
            kids.push(rec(
                0,
                0,
                od::CHILD_ANCHOR,
                &u32s(&[l as u32, t as u32, r as u32, bt as u32]),
            ));
        } else {
            let a: Vec<u8> = [t, l, r, bt].iter().flat_map(|v| v.to_le_bytes()).collect();
            kids.push(rec(0, 0, od::CLIENT_ANCHOR, &a));
        }
        let mut data = Vec::new();
        if let Some((pos, kind)) = self.placeholder {
            let mut b = pos.to_le_bytes().to_vec();
            b.extend([kind, 0, 0, 0]);
            data.push(rec(0, 0, 0x0BC3, &b));
        }
        if let Some(l) = self.link {
            data.push(interactive(l));
        }
        if !data.is_empty() {
            kids.push(cont(od::CLIENT_DATA, 0, &data));
        }
        if !self.text.is_empty() {
            kids.push(rec(0xF, 0, od::CLIENT_TEXTBOX, &self.text));
        }
        cont(od::SP_CONTAINER, 0, &kids)
    }
}

/// A drawing (`Drawing` record) with these shapes and an optional background fill.
pub fn drawing(id: u16, shapes: &[Vec<u8>], background: Option<u32>) -> Vec<u8> {
    let patriarch = cont(
        od::SP_CONTAINER,
        0,
        &[
            rec(1, 0, od::FSPGR, &[0; 16]),
            rec(2, 0, od::FSP, &u32s(&[id as u32 * 1024, 0x5])),
        ],
    );
    let mut group = vec![patriarch];
    group.extend_from_slice(shapes);
    let mut dg = vec![
        rec(
            0,
            id,
            od::FDG,
            &u32s(&[shapes.len() as u32 + 1, id as u32 * 1024 + 99]),
        ),
        cont(od::SPGR_CONTAINER, 0, &group),
    ];
    if let Some(c) = background {
        let fopt = [(0x0181u16, c), (0x01BF, 0x0010_0010)];
        let mut b = Vec::new();
        for (i, v) in fopt {
            b.extend(i.to_le_bytes());
            b.extend(v.to_le_bytes());
        }
        dg.push(cont(
            od::SP_CONTAINER,
            0,
            &[
                rec(2, 1, od::FSP, &u32s(&[id as u32 * 1024 + 1, 0xC00])),
                rec(3, 2, od::FOPT, &b),
            ],
        ));
    }
    cont(0x040C, 0, &[cont(od::DG_CONTAINER, 0, &dg)])
}

fn slide_atom(master: u32, notes: u32, flags: u16) -> Vec<u8> {
    let mut b = 0u32.to_le_bytes().to_vec();
    b.extend([0u8; 8]);
    b.extend(master.to_le_bytes());
    b.extend(notes.to_le_bytes());
    b.extend(flags.to_le_bytes());
    b.extend([0, 0]);
    rec(2, 0, 0x03EF, &b)
}

fn scheme(c: [u32; 8]) -> Vec<u8> {
    rec(0, 1, 0x07F0, &u32s(&c))
}

fn master_style(instance: u16, levels: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
    let mut b = (levels.len() as u16).to_le_bytes().to_vec();
    for (i, (p, c)) in levels.iter().enumerate() {
        if instance >= 5 {
            b.extend((i as u16).to_le_bytes());
        }
        b.extend(p);
        b.extend(c);
    }
    rec(0, instance, 0x0FA3, &b)
}

fn slide_persist(persist: u32, slide_id: u32) -> Vec<u8> {
    rec(0, 0, 0x03F3, &u32s(&[persist, 0, 0, slide_id, 0]))
}

/// A 4×4 red PNG.
pub fn png() -> Vec<u8> {
    let mut img = tiny_skia::Pixmap::new(PNG_W, PNG_W).expect("pixmap");
    img.fill(tiny_skia::Color::from_rgba8(0xE0, 0x20, 0x20, 0xFF));
    img.encode_png().expect("png")
}

const RGB: u32 = 0xFE00_0000;

fn slide2(body: &str, notes: u32) -> Vec<u8> {
    let rect = Sp {
        props: &[
            (0x0181, 0x00CC_6633),
            (0x01BF, 0x0010_0010),
            (0x01FF, 0x0008_0008),
            (0x01C0, 0x0000_0000),
        ],
        text: text(
            4,
            body,
            true,
            &[pf(10, 0, &pf_exc(None, None, None))],
            &[[
                10u32.to_le_bytes().to_vec(),
                cf_exc(None, None, Some(20), Some(RGB | 0xFF_FFFF)),
            ]
            .concat()],
        ),
        ..Sp::new(1, 2049, [480, 480, 2400, 1440])
    };
    let pic = Sp {
        props: &[(0x4000 | 0x0104, 1)],
        ..Sp::new(75, 2050, [2880, 480, 4800, 2400])
    };
    let label = "Trang chủ ở đây";
    let mut tb = plain(4, label);
    tb.extend(interactive(1));
    tb.extend(rec(0, 0, 0x0FDF, &u32s(&[0, 9])));
    let link_box = Sp {
        props: &[(0x01BF, 0x0010_0000), (0x01FF, 0x0008_0000)],
        text: tb,
        ..Sp::new(202, 2051, [480, 2880, 4800, 3360])
    };
    let d = drawing(2, &[rect.bytes(), pic.bytes(), link_box.bytes()], None);
    cont(0x03EE, 0, &[slide_atom(MASTER_ID, notes, 0x7), d])
}

fn notes(slide: u32, id: u16, s: &str) -> Vec<u8> {
    let body = Sp {
        placeholder: Some((1, 12)),
        text: plain(2, s),
        ..Sp::new(1, id as u32 * 1024 + 2, [480, 2880, 3840, 5280])
    };
    cont(
        0x03F0,
        0,
        &[
            rec(1, 0, 0x03F1, &u32s(&[slide, 0])),
            drawing(id, &[body.bytes()], None),
        ],
    )
}

/// The three-slide sample deck (see the module docs).
pub fn sample(incremental: bool) -> Vec<u8> {
    let blip = rec(
        0,
        0x6E0,
        0xF01E,
        &[vec![0x11; 16], vec![0xFF], png()].concat(),
    );
    sample_deck(incremental, true, None, 6, blip)
}

/// The sample deck with one damaged record (BIN35): the last record of slide 1 states 64 bytes
/// more than its container holds. The lenient reader clamps it, losing nothing.
pub fn sample_damaged() -> Vec<u8> {
    use super::persist::Persist;
    let input = sample(false);
    let persist = super::convert(&input).expect("sample").index.slides[0].persist;
    let file = crate::cfb::Compound::open(&input, &crate::cfb::Limits::default()).expect("cfb");
    let mut stream = file.stream("PowerPoint Document").expect("stream");
    let p = Persist::read(&stream, &[]).expect("persist");
    let slide = p
        .object(persist, &crate::odraw::Limits::default())
        .expect("slide 1");
    let last = slide.children.last().expect("a child").offset;
    let len = u32::from_le_bytes(stream[last + 4..last + 8].try_into().expect("4 bytes"));
    stream[last + 4..last + 8].copy_from_slice(&(len + 64).to_le_bytes());
    let mut w = crate::cfb::Writer::copy_of(&file).expect("cfb");
    w.replace("PowerPoint Document", stream);
    w.finish().expect("cfb")
}

/// The sample deck without any notes (no notes pages, no notes list, no notes master).
pub fn sample_without_notes() -> Vec<u8> {
    let blip = rec(
        0,
        0x6E0,
        0xF01E,
        &[vec![0x11; 16], vec![0xFF], png()].concat(),
    );
    sample_deck(false, false, None, 6, blip)
}

/// The sample deck with a metafile (an EMF or WMF file) as its picture instead of the PNG.
pub fn sample_with_metafile(emf: bool, bytes: &[u8]) -> Vec<u8> {
    use crate::doc::test_draw::Img;
    let img = if emf { Img::Emf } else { Img::Wmf };
    sample_deck(false, true, None, img.ids().0, img.blip(bytes))
}

/// The sample deck with a title master, which no slide uses: a coloured band, and with
/// `placeholders` a title and a subtitle.
pub fn sample_with_title_master(placeholders: bool) -> Vec<u8> {
    let blip = rec(
        0,
        0x6E0,
        0xF01E,
        &[vec![0x11; 16], vec![0xFF], png()].concat(),
    );
    let mut shapes = vec![Sp {
        props: &[(0x0181, 0x00CC_6633), (0x01BF, 0x0010_0010)],
        ..Sp::new(1, 7169, [0, 0, 5760, 240])
    }
    .bytes()];
    if placeholders {
        shapes.push(
            Sp {
                placeholder: Some((0, 3)),
                text: plain(6, "Tiêu đề trang bìa"),
                ..Sp::new(1, 7170, [480, 1200, 5280, 2160])
            }
            .bytes(),
        );
        shapes.push(
            Sp {
                placeholder: Some((1, 4)),
                text: plain(5, "Phụ đề"),
                ..Sp::new(1, 7171, [960, 2400, 4800, 3360])
            }
            .bytes(),
        );
    }
    let master = cont(
        0x03EE,
        0,
        &[slide_atom(MASTER_ID, 0, 0x7), drawing(7, &shapes, None)],
    );
    sample_deck(false, true, Some(master), 6, blip)
}

/// `title_master` needs the notes: it comes after them in the persist directory.
fn sample_deck(
    incremental: bool,
    with_notes: bool,
    title_master: Option<Vec<u8>>,
    blip_type: u8,
    blip: Vec<u8>,
) -> Vec<u8> {
    let mut masters = vec![slide_persist(2, MASTER_ID)];
    if title_master.is_some() {
        masters.push(slide_persist(8, MASTER_ID + 1));
    }
    let note_id = |id: u32| if with_notes { id } else { 0 };
    let master_body = [
        (
            pf_exc(Some(true), Some('\u{2022}'), Some((0, 0))),
            cf_exc(None, Some(0), Some(32), Some(0x0100_0000)),
        ),
        (
            pf_exc(Some(true), Some('\u{2013}'), Some((540, 270))),
            cf_exc(None, None, Some(28), None),
        ),
    ];
    let master = cont(
        0x03F8,
        0,
        &[
            slide_atom(0, 0, 0),
            scheme([
                0xFFFFFF, 0x000000, 0x808080, 0x003399, 0xFFEECC, 0xCC6633, 0xFF0000, 0x800080,
            ]),
            master_style(
                0,
                &[(
                    pf_exc(Some(false), None, None),
                    cf_exc(Some(true), Some(0), Some(44), Some(0x0300_0000)),
                )],
            ),
            master_style(1, &master_body),
            master_style(
                2,
                &[(
                    pf_exc(Some(false), None, None),
                    cf_exc(None, Some(0), Some(12), None),
                )],
            ),
            master_style(
                4,
                &[(
                    pf_exc(Some(false), None, None),
                    cf_exc(None, Some(0), Some(18), None),
                )],
            ),
            drawing(
                1,
                &[
                    Sp {
                        placeholder: Some((0, 1)),
                        text: plain(0, "Tiêu đề mẫu"),
                        ..Sp::new(1, 1025, [480, 240, 5280, 960])
                    }
                    .bytes(),
                    Sp {
                        placeholder: Some((1, 2)),
                        text: plain(1, "Nội dung mẫu"),
                        ..Sp::new(1, 1026, [480, 1200, 5280, 3840])
                    }
                    .bytes(),
                ],
                Some(0x0800_0000),
            ),
        ],
    );

    let body_text = "Doanh thu tăng\rChi phí giảm\rChi tiết";
    let body = text(
        1,
        body_text,
        false,
        &[
            pf(15, 0, &pf_exc(None, None, None)),
            pf(13, 0, &pf_exc(None, None, None)),
            pf(9, 1, &pf_exc(None, None, None)),
        ],
        &[
            [
                9u32.to_le_bytes().to_vec(),
                cf_exc(Some(true), None, None, None),
            ]
            .concat(),
            [28u32.to_le_bytes().to_vec(), cf_exc(None, None, None, None)].concat(),
        ],
    );
    let s1 = cont(
        0x03EE,
        0,
        &[
            slide_atom(MASTER_ID, note_id(0x100), 0x7),
            drawing(
                2,
                &[
                    Sp {
                        placeholder: Some((0, 13)),
                        text: rec(0, 0, 0x0F9E, &0u32.to_le_bytes()),
                        ..Sp::new(1, 2049, [480, 240, 5280, 960])
                    }
                    .bytes(),
                    Sp {
                        placeholder: Some((1, 14)),
                        text: body,
                        ..Sp::new(1, 2050, [480, 1200, 5280, 3840])
                    }
                    .bytes(),
                ],
                None,
            ),
        ],
    );

    // Slide 3: a 2×2 table (a group flagged as a table) and an ellipse that links.
    let cell = |id: u32, a: [i16; 4], s: &str| {
        Sp {
            child: true,
            text: plain(4, s),
            props: &[(0x0181, 0x00F0_E0D0), (0x01BF, 0x0010_0010)],
            ..Sp::new(1, id, a)
        }
        .bytes()
    };
    let mut grect = Vec::new();
    for v in [0i32, 0, 2000, 800] {
        grect.extend(v.to_le_bytes());
    }
    let head = cont(
        od::SP_CONTAINER,
        0,
        &[
            rec(1, 0, od::FSPGR, &grect),
            rec(2, 0, od::FSP, &u32s(&[3073, 0x201])),
            rec(3, 1, od::FOPT, &[0xA0, 0x03, 1, 0, 0, 0]),
            rec(
                0,
                0,
                od::CLIENT_ANCHOR,
                &[0xE0, 1, 0xE0, 1, 0xB0, 0x13, 0x00, 0x05],
            ),
        ],
    );
    let line = Sp {
        child: true,
        ..Sp::new(20, 3078, [0, 400, 2000, 400])
    }
    .bytes();
    let table = cont(
        od::SPGR_CONTAINER,
        0,
        &[
            head,
            cell(3074, [0, 0, 1000, 400], "Tên"),
            cell(3075, [1000, 0, 2000, 400], "Số"),
            cell(3076, [0, 400, 1000, 800], "Táo"),
            cell(3077, [1000, 400, 2000, 800], "12"),
            line,
        ],
    );
    let ellipse = Sp {
        link: Some(1),
        props: &[(0x0181, 0x0800_0005)],
        ..Sp::new(3, 3079, [3600, 2880, 4800, 3600])
    }
    .bytes();
    let s3 = cont(
        0x03EE,
        0,
        &[
            slide_atom(MASTER_ID, 0, 0x7),
            drawing(4, &[table, ellipse], None),
        ],
    );

    let mut fbse = vec![blip_type, blip_type];
    fbse.extend([0x11; 16]);
    fbse.extend(0xFFu16.to_le_bytes());
    fbse.extend(u32s(&[blip.len() as u32, 1, 0, 0]));
    let mut outline = slide_persist(3, 256);
    outline.extend(text(0, "Báo cáo quý", false, &[], &[]));
    let mut link = cont(
        0x0FD7,
        0,
        &[
            rec(0, 0, 0x0FD3, &1u32.to_le_bytes()),
            rec(0, 0, 0x0FBA, &utf16("Trang chủ")),
            rec(0, 1, 0x0FBA, &utf16("https://example.com/")),
        ],
    );
    link = cont(0x0409, 0, &[rec(0, 0, 0x040A, &1u32.to_le_bytes()), link]);
    let fonts = cont(
        0x07D5,
        0,
        &[
            rec(0, 0, 0x0FB7, &font("Arial")),
            rec(0, 1, 0x0FB7, &font("Times New Roman")),
        ],
    );
    let mut doc_atom = u32s(&[5760, 4320, 4320, 5760, 1, 2, 0, 0]);
    doc_atom.extend([1, 0, 0, 0, 0, 0, 0, 0]);
    let doc = cont(
        0x03E8,
        0,
        &[
            rec(1, 0, 0x03E9, &doc_atom),
            link,
            cont(0x03F2, 0, &[fonts]),
            cont(
                0x040B,
                0,
                &[cont(
                    od::DGG_CONTAINER,
                    0,
                    &[
                        rec(0, 0, 0xF006, &u32s(&[5120, 1, 0, 0])),
                        rec(0xF, 1, od::BSTORE_CONTAINER, &rec(2, 6, od::FBSE, &fbse)),
                    ],
                )],
            ),
            cont(0x0FF0, 1, &masters),
            cont(
                0x0FF0,
                0,
                &[outline, slide_persist(4, 257), slide_persist(5, 258)],
            ),
        ]
        .into_iter()
        .chain(with_notes.then(|| {
            cont(
                0x0FF0,
                2,
                &[slide_persist(6, 0x100), slide_persist(7, 0x101)],
            )
        }))
        .collect::<Vec<_>>(),
    );

    let mut stream = Vec::new();
    let objects = [
        doc,
        master,
        s1,
        slide2("Blue box!", note_id(0x101)),
        s3,
        notes(256, 5, "Ghi chú slide một"),
        notes(257, 6, "Ghi chú slide hai"),
    ];
    let objects = &objects[..if with_notes { 7 } else { 5 }];
    let mut offsets = Vec::new();
    for o in objects.iter().chain(&title_master) {
        offsets.push(stream.len() as u32);
        stream.extend(o);
    }
    let mut edit = append_edit(&mut stream, 1, &offsets, 0);
    if incremental {
        let at = stream.len() as u32;
        stream.extend(slide2("New box!!", note_id(0x101)));
        edit = append_edit(&mut stream, 4, &[at], edit);
    }
    let mut cu = u32s(&[0x14, 0xE391_C05F, edit]);
    cu.extend(2u16.to_le_bytes());
    cu.extend(0x03F4u16.to_le_bytes());
    cu.extend([3, 0, 0, 0]);
    cu.extend(b"qa");
    cu.extend(8u32.to_le_bytes());
    let current_user = rec(0, 0, 0x0FF6, &cu);
    crate::cfb::Writer::new()
        .stream("Current User", current_user)
        .stream("PowerPoint Document", stream)
        .stream("Pictures", blip)
        .finish()
        .expect("cfb")
}

fn font(name: &str) -> Vec<u8> {
    let mut b = utf16(name);
    b.resize(64, 0);
    b.extend([0, 0, 0, 0]);
    b
}

/// Appends a persist directory (`first`.. with `offsets`) and a user edit pointing back at
/// `last`; returns the edit's offset.
fn append_edit(stream: &mut Vec<u8>, first: u32, offsets: &[u32], last: u32) -> u32 {
    let dir_at = stream.len() as u32;
    let mut d = vec![first | ((offsets.len() as u32) << 20)];
    d.extend(offsets);
    stream.extend(rec(0, 0, 0x1772, &u32s(&d)));
    let edit_at = stream.len() as u32;
    let seed = (first + offsets.len() as u32).max(8);
    let mut e = u32s(&[258, 0x0300_0000, last, dir_at, 1, seed]);
    e.extend([1, 0, 0, 0]);
    stream.extend(rec(0, 0, 0x0FF5, &e));
    edit_at
}
