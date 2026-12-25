//! Pictures, a floating shape and a text box for the `.doc` test writer.
//!
//! - An **inline picture** is a `0x01` character whose `sprmCPicLocation` is the offset
//!   [`TestArt::inline`] returned: a `PICF`, an OfficeArt shape and the BLIP, in the `Data`
//!   stream.
//! - A **floating shape** is a `0x08` character in the main text. The n-th `0x08` takes the
//!   n-th entry of [`TestArt::floats`] (`PlcfSpa` entry and OfficeArt shape); its picture is
//!   a delay-stream BLIP in the `WordDocument` stream.
//! - A **text box** shape names its story by number ([`TestArt::add_box`]); the paragraphs go
//!   in the text box story.

use crate::odraw::records::types as od;
use crate::ppt::test_writer::{cont, rec};

use super::test_stories::TextBuf;
use super::test_writer::{cat, para, run, run_of, s8, sample_doc, sprm, Doc, Para, Pieces};

/// The picture formats the writer can store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Img {
    Png,
    Jpeg,
    /// A Windows metafile (the bytes are stored as they are).
    Wmf,
    /// An enhanced metafile (stored as they are).
    Emf,
}

impl Img {
    /// `MSOBLIPTYPE`, BLIP record type and instance.
    pub fn ids(self) -> (u8, u16, u16) {
        match self {
            Img::Png => (6, 0xF01E, 0x6E0),
            Img::Jpeg => (5, 0xF01D, 0x46A),
            Img::Wmf => (3, 0xF01B, 0x216),
            Img::Emf => (2, 0xF01A, 0x3D4),
        }
    }

    pub fn blip(self, bytes: &[u8]) -> Vec<u8> {
        let (_, t, inst) = self.ids();
        let mut body = vec![0x11u8; 16];
        if matches!(self, Img::Wmf | Img::Emf) {
            // OfficeArtMetafileHeader: size, bounds, size, saved size, compression (of a large
            // one), filter.
            let deflated = (bytes.len() > 1 << 20).then(|| {
                let mut z = flate2::write::ZlibEncoder::new(vec![], Default::default());
                std::io::Write::write_all(&mut z, bytes).unwrap();
                z.finish().unwrap()
            });
            let saved = deflated.as_deref().unwrap_or(bytes);
            body.extend((bytes.len() as u32).to_le_bytes());
            body.extend([0u8; 24]);
            body.extend((saved.len() as u32).to_le_bytes());
            body.extend([if deflated.is_some() { 0 } else { 0xFE }, 0xFE]);
            body.extend(saved);
            return rec(0, inst, t, &body);
        } else {
            body.push(0xFF);
        }
        body.extend(bytes);
        rec(0, inst, t, &body)
    }

    /// An `OfficeArtFBSE`; the BLIP follows it when `embed`, else it is at `delay` in the
    /// delay stream.
    pub fn fbse(self, bytes: &[u8], embed: bool, delay: u32) -> Vec<u8> {
        let blip = self.blip(bytes);
        let mut b = vec![self.ids().0; 2];
        b.extend([0x11u8; 16]);
        b.extend(0xFFu16.to_le_bytes());
        for v in [blip.len() as u32, 1, if embed { 0 } else { delay }, 0] {
            b.extend(v.to_le_bytes());
        }
        if embed {
            b.extend(blip);
        }
        rec(6, self.ids().0 as u16, od::FBSE, &b)
    }
}

/// What a floating shape shows.
#[derive(Clone)]
pub enum What {
    Picture(Img, Vec<u8>),
    /// The text box with this number (from 1, in [`TestArt::add_box`] order).
    TextBox(usize),
    /// A plain rectangle with this RGB fill.
    Rect(u32),
    /// A rectangle with this RGB fill and its own `posrelh` and `posrelv` properties.
    PlacedRect(u32, u32, u32),
    /// A group whose coordinate space is (0, 0)-(100, 100), with a text box (by number) and
    /// a rectangle (RGB fill) at their rectangles in that space.
    Group(usize, [i32; 4], u32, [i32; 4]),
}

/// One floating shape.
#[derive(Clone)]
pub struct TestFloat {
    pub spid: u32,
    /// Left, top, right, bottom in twips.
    pub rect: [i32; 4],
    /// The `FSPA` flags, see [`fspa_bits`].
    pub bits: u16,
    pub what: What,
}

#[derive(Default, Clone)]
pub struct TestArt {
    /// The `Data` stream.
    pub data: Vec<u8>,
    pub floats: Vec<TestFloat>,
    /// Paragraphs of each text box, box 1 first.
    pub boxes: Vec<Vec<Para>>,
}

/// `FSPA` flags: `bx` (0 margin, 1 page, 2 column), `by` (0 margin, 1 page, 2 paragraph),
/// `wr` (1 top and bottom, 2 square, 3 none), `wrk` and whether the shape is behind the text.
pub fn fspa_bits(bx: u16, by: u16, wr: u16, wrk: u16, below: bool) -> u16 {
    (bx << 1) | (by << 3) | (wr << 5) | (wrk << 9) | (u16::from(below) << 14)
}

fn fopt(props: &[(u16, u32)], complex: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    for (id, v) in props {
        b.extend(id.to_le_bytes());
        b.extend(v.to_le_bytes());
    }
    b.extend(complex);
    rec(3, props.len() as u16, od::FOPT, &b)
}

fn utf16z(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain([0])
        .flat_map(|u| u.to_le_bytes())
        .collect()
}

fn sp(spt: u16, spid: u32, props: &[(u16, u32)], complex: &[u8]) -> Vec<u8> {
    let mut fsp = spid.to_le_bytes().to_vec();
    fsp.extend(0xA00u32.to_le_bytes());
    cont(
        od::SP_CONTAINER,
        0,
        &[rec(2, spt, od::FSP, &fsp), fopt(props, complex)],
    )
}

impl TestArt {
    /// Stores an inline picture of `size` twips with alt text and a left crop (16.16
    /// fraction); returns its offset in the `Data` stream, for `sprmCPicLocation`.
    pub fn inline(
        &mut self,
        kind: Img,
        bytes: &[u8],
        size: (i16, i16),
        alt: &str,
        crop_left: u32,
    ) -> u32 {
        let descr = utf16z(alt);
        let mut props = vec![(0x4104u16, 1u32), (0x0102, crop_left)];
        let mut complex = Vec::new();
        if !alt.is_empty() {
            props.push((0x8381, descr.len() as u32));
            complex = descr;
        }
        let shape = sp(75, 1025, &props, &complex);
        let rest = [shape, kind.fbse(bytes, true, 0)].concat();
        let mut picf = vec![0u8; 0x44];
        picf[4..6].copy_from_slice(&0x44u16.to_le_bytes());
        picf[6..8].copy_from_slice(&0x64u16.to_le_bytes());
        picf[28..30].copy_from_slice(&size.0.to_le_bytes());
        picf[30..32].copy_from_slice(&size.1.to_le_bytes());
        // Scale 100 % (per mille).
        picf[32..34].copy_from_slice(&1000u16.to_le_bytes());
        picf[34..36].copy_from_slice(&1000u16.to_le_bytes());
        let lcb = (picf.len() + rest.len()) as u32;
        picf[0..4].copy_from_slice(&lcb.to_le_bytes());
        let at = self.data.len() as u32;
        self.data.extend(picf);
        self.data.extend(rest);
        at
    }

    /// Adds a text box story and returns its number (from 1).
    pub fn add_box(&mut self, paras: Vec<Para>) -> usize {
        self.boxes.push(paras);
        self.boxes.len()
    }

    /// Appends the delay-stream BLIPs to `wd` and returns the table-stream structures:
    /// `(FIB pair index, bytes)` for `PlcfSpa` (40) and `OfficeArtContent` (50).
    pub fn structures(&self, tb: &TextBuf, ccp: u32, wd: &mut Vec<u8>) -> Vec<(usize, Vec<u8>)> {
        if self.floats.is_empty() {
            return Vec::new();
        }
        let anchors: Vec<u32> = (0..ccp)
            .filter(|cp| tb.units[*cp as usize] == 0x08)
            .collect();
        assert_eq!(
            anchors.len(),
            self.floats.len(),
            "one 0x08 per floating shape"
        );
        // BLIPs of the pictures, one store entry each.
        let mut entries = Vec::new();
        let mut shapes = Vec::new();
        for f in &self.floats {
            shapes.push(match &f.what {
                What::Picture(kind, bytes) => {
                    while !wd.len().is_multiple_of(4) {
                        wd.push(0);
                    }
                    let at = wd.len() as u32;
                    wd.extend(kind.blip(bytes));
                    entries.push(kind.fbse(bytes, false, at));
                    let pib = entries.len() as u32;
                    sp(75, f.spid, &[(0x4104, pib)], &[])
                }
                What::TextBox(n) => sp(202, f.spid, &[(0x0080, (*n as u32) << 16)], &[]),
                What::Rect(rgb) => sp(1, f.spid, &[(0x0181, *rgb), (0x01BF, 0x0010_0010)], &[]),
                What::Group(n, box_at, rgb, rect_at) => {
                    let child = |at: &[i32; 4], spt: u16, spid: u32, props: &[(u16, u32)]| {
                        let mut fsp = spid.to_le_bytes().to_vec();
                        fsp.extend(0xA02u32.to_le_bytes()); // child, has anchor, has spt
                        let anchor: Vec<u8> = at.iter().flat_map(|v| v.to_le_bytes()).collect();
                        cont(
                            od::SP_CONTAINER,
                            0,
                            &[
                                rec(2, spt, od::FSP, &fsp),
                                fopt(props, &[]),
                                rec(0, 0, od::CHILD_ANCHOR, &anchor),
                            ],
                        )
                    };
                    let mut fsp = f.spid.to_le_bytes().to_vec();
                    fsp.extend(0x201u32.to_le_bytes()); // group, has anchor
                    let space: Vec<u8> = [0i32, 0, 100, 100]
                        .iter()
                        .flat_map(|v| v.to_le_bytes())
                        .collect();
                    let head = cont(
                        od::SP_CONTAINER,
                        0,
                        &[rec(1, 0, od::FSPGR, &space), rec(2, 0, od::FSP, &fsp)],
                    );
                    cont(
                        od::SPGR_CONTAINER,
                        0,
                        &[
                            head,
                            child(box_at, 202, f.spid + 1, &[(0x0080, (*n as u32) << 16)]),
                            child(
                                rect_at,
                                1,
                                f.spid + 2,
                                &[(0x0181, *rgb), (0x01BF, 0x0010_0010)],
                            ),
                        ],
                    )
                }
                What::PlacedRect(rgb, h, v) => sp(
                    1,
                    f.spid,
                    &[
                        (0x0181, *rgb),
                        (0x01BF, 0x0010_0010),
                        (0x0390, *h),
                        (0x0392, *v),
                    ],
                    &[],
                ),
            });
        }
        let dgg = cont(
            od::DGG_CONTAINER,
            0,
            &[
                rec(0, 0, 0xF006, &[0; 16]),
                cont(od::BSTORE_CONTAINER, entries.len() as u16, &entries),
            ],
        );
        let patriarch = cont(
            od::SP_CONTAINER,
            0,
            &[
                rec(1, 0, od::FSPGR, &[0; 16]),
                rec(2, 0, od::FSP, &[0, 4, 0, 0, 5, 0, 0, 0]),
            ],
        );
        let mut group = vec![patriarch];
        group.extend(shapes);
        let dg = cont(
            od::DG_CONTAINER,
            1,
            &[
                rec(0, 1, od::FDG, &[0; 8]),
                cont(od::SPGR_CONTAINER, 0, &group),
            ],
        );
        let content = cat(&[dgg, vec![0], dg]);
        let mut spa: Vec<u8> = anchors
            .iter()
            .copied()
            .chain([ccp])
            .flat_map(|c| c.to_le_bytes())
            .collect();
        for f in &self.floats {
            spa.extend(f.spid.to_le_bytes());
            for v in f.rect {
                spa.extend(v.to_le_bytes());
            }
            spa.extend(f.bits.to_le_bytes());
            spa.extend(0u32.to_le_bytes());
        }
        vec![(40, spa), (50, content)]
    }
}

pub fn png() -> Vec<u8> {
    crate::ppt::test_writer::png()
}

pub fn jpeg() -> Vec<u8> {
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut out)
        .encode(&[128u8; 8 * 8 * 3], 8, 8, image::ExtendedColorType::Rgb8)
        .unwrap();
    out
}

/// The sample document with one inline picture, `wmf` (a real Windows metafile), 1440 x 720
/// twips, in a paragraph of its own after the first one.
pub fn metafile_doc(wmf: &[u8]) -> Doc {
    let mut doc = sample_doc(Pieces::Unicode);
    let loc = doc
        .extra
        .art
        .inline(Img::Wmf, wmf, (1440, 720), "Logo công ty", 0);
    let pic = cat(&[s8(0x0855, 1), sprm(0x6A03, &loc.to_le_bytes())]);
    doc.paras
        .insert(1, para(0, vec![], vec![run("\u{1}", pic)], 0x0D));
    doc
}

/// The sample document with an inline PNG, a square-wrapped floating JPEG, a text box and a WMF.
pub fn pictures_doc() -> Doc {
    let mut doc = sample_doc(Pieces::Unicode);
    let art = &mut doc.extra.art;
    let loc = art.inline(Img::Png, &png(), (1440, 720), "Biểu đồ doanh thu", 0x2000);
    let note = art.add_box(vec![
        para(0, vec![], vec![run_of("Hộp văn bản")], 0x0D),
        para(0, vec![], vec![run_of("dòng hai")], 0x0D),
    ]);
    let square = fspa_bits(0, 2, 2, 0, false);
    art.floats = vec![
        TestFloat {
            spid: 2001,
            rect: [0, 100, 2880, 1540],
            bits: square,
            what: What::Picture(Img::Jpeg, jpeg()),
        },
        TestFloat {
            spid: 2002,
            rect: [3000, 0, 6000, 900],
            bits: fspa_bits(1, 1, 3, 0, true),
            what: What::TextBox(note),
        },
        TestFloat {
            spid: 2003,
            rect: [0, 2000, 2880, 2720],
            bits: fspa_bits(2, 2, 1, 0, false),
            what: What::Picture(Img::Wmf, vec![1, 2, 3, 4]),
        },
    ];
    let pic = cat(&[s8(0x0855, 1), sprm(0x6A03, &loc.to_le_bytes())]);
    let anchor = cat(&[s8(0x0855, 1)]);
    let inserted = [
        para(0, vec![], vec![run("\u{1}", pic)], 0x0D),
        para(
            0,
            vec![],
            vec![
                run_of("Chữ quanh ảnh "),
                run("\u{8}", anchor.clone()),
                run("\u{8}", anchor.clone()),
                run("\u{8}", anchor),
            ],
            0x0D,
        ),
    ];
    for (i, p) in inserted.into_iter().enumerate() {
        doc.paras.insert(1 + i, p);
    }
    doc
}

/// The BIN44 QA document: the pictures sample whose text box is a group 300 × 90 pt at 150 pt
/// from the page's left edge, with the text box in its left half and a red rectangle in its
/// bottom-right quarter.
pub fn group_doc() -> Doc {
    let mut doc = pictures_doc();
    let group = &mut doc.extra.art.floats[1];
    group.rect = [3000, 0, 9000, 1800];
    group.what = What::Group(1, [0, 0, 50, 100], 0xFF0000, [50, 50, 100, 100]);
    doc
}

/// The BIN18 QA document: the pictures sample with a second inline picture, a paragraph with
/// a DATE field and a footer on the first section (beside the sample's table, whose last row
/// merges two cells the old way).
pub fn pictures_fields_doc() -> Doc {
    let mut doc = pictures_doc();
    let loc = doc
        .extra
        .art
        .inline(Img::Png, &png(), (2160, 1080), "Ảnh thứ hai", 0);
    let pic = cat(&[s8(0x0855, 1), sprm(0x6A03, &loc.to_le_bytes())]);
    doc.paras
        .insert(3, para(0, vec![], vec![run("\u{1}", pic)], 0x0D));
    doc.paras.insert(
        4,
        para(
            0,
            vec![],
            vec![run_of(
                "Ngày lập \u{13}DATE \\@ \"dd/MM/yyyy\"\u{14}30/11/2026\u{15}",
            )],
            0x0D,
        ),
    );
    let mut headers = vec![vec![]; 9];
    headers.push(vec![para(0, vec![], vec![run_of("Chân trang")], 0x0D)]);
    headers.extend(vec![vec![]; 8]);
    doc.extra.headers = headers;
    doc
}
