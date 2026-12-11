//! `AMBD` codec: round trips over generated lists, the golden file, and rejection of
//! malformed input without panics.

use super::*;
use crate::display::codec::{op, HEADER_LEN, MAGIC, MAX_COUNT, MAX_RUN, VERSION_1, VERSION_2};
use crate::location::Location;

fn random_path(r: &mut Rng) -> Path {
    let mut p = Path::new().move_to(r.f(-50.0, 300.0), r.f(-50.0, 300.0));
    for _ in 0..r.below(6) {
        p = match r.below(4) {
            0 => p.line_to(r.f(0.0, 200.0), r.f(0.0, 200.0)),
            1 => p.quad_to(
                r.f(0.0, 200.0),
                r.f(0.0, 200.0),
                r.f(0.0, 200.0),
                r.f(0.0, 200.0),
            ),
            2 => p.cubic_to(
                r.f(0.0, 9.0),
                r.f(0.0, 9.0),
                r.f(0.0, 9.0),
                r.f(0.0, 9.0),
                r.f(0.0, 9.0),
                r.f(0.0, 9.0),
            ),
            _ => p.close(),
        };
    }
    p
}

fn random_stroke(r: &mut Rng) -> Stroke {
    let mut s = Stroke::new(r.f(0.0, 4.0));
    s.cap = [LineCap::Butt, LineCap::Round, LineCap::Square][r.below(3) as usize];
    s.join = [LineJoin::Miter, LineJoin::Round, LineJoin::Bevel][r.below(3) as usize];
    if r.below(2) == 0 {
        s = s.with_dash(
            (0..r.below(4)).map(|_| r.f(0.5, 5.0)).collect(),
            r.f(0.0, 3.0),
        );
    }
    s
}

fn random_rect(r: &mut Rng) -> Rect {
    Rect::new(
        r.f(-10.0, 400.0),
        r.f(-10.0, 600.0),
        r.f(0.0, 200.0),
        r.f(0.0, 200.0),
    )
}

/// A generated list using every item kind, nested states and shared resources.
pub(super) fn random_list(seed: u64, n: usize) -> DisplayList {
    let mut r = Rng(seed | 1);
    let mut b = DisplayListBuilder::new(r.f(1.0, 600.0), r.f(1.0, 850.0));
    let words = [
        "Báo cáo",
        "tài chính",
        "hợp nhất",
        "Thuyết minh",
        "ỗ ẫ ự",
        "",
        "x",
    ];
    for _ in 0..n {
        match r.below(12) {
            0 => {
                b.fill_rect(random_rect(&mut r), r.color());
            }
            1 => {
                let (rect, s, c) = (random_rect(&mut r), random_stroke(&mut r), r.color());
                b.stroke_rect(rect, s, c);
            }
            2 => {
                let rule = if r.below(2) == 0 {
                    FillRule::NonZero
                } else {
                    FillRule::EvenOdd
                };
                let (p, c) = (random_path(&mut r), r.color());
                b.fill_path(p, rule, c);
            }
            3 => {
                let (p, s, c) = (random_path(&mut r), random_stroke(&mut r), r.color());
                b.stroke_path(p, s, c);
            }
            4 | 5 => {
                let font = b.font(&noto(r.below(2) == 0));
                let glyphs = (0..r.below(12))
                    .map(|i| RunGlyph {
                        id: r.below(900) as u16,
                        x: i as f32 * 6.0,
                        y: r.f(-3.0, 0.0),
                    })
                    .collect();
                let run = GlyphRun {
                    font,
                    size: r.f(6.0, 30.0),
                    color: r.color(),
                    x: r.f(0.0, 400.0),
                    y: r.f(0.0, 800.0),
                    letter_spacing: if r.below(3) == 0 { r.f(0.0, 2.0) } else { 0.0 },
                    text: words[r.below(words.len() as u64) as usize].to_string(),
                    glyphs,
                };
                b.glyph_run(run);
            }
            6 => {
                let img = b.image(
                    if r.below(2) == 0 {
                        "image/png"
                    } else {
                        "image/jpeg"
                    },
                    &[r.below(3) as u8; 7],
                );
                let crop = (r.below(2) == 0).then(|| Rect::new(0.1, 0.2, 0.5, 0.6));
                let dest = random_rect(&mut r);
                b.draw_image(img, dest, crop);
            }
            7 => {
                if r.below(2) == 0 {
                    b.push_clip_rect(random_rect(&mut r));
                } else {
                    let p = random_path(&mut r);
                    b.push_clip_path(p, FillRule::EvenOdd);
                }
            }
            8 => {
                let t = Affine::rotate(r.f(-90.0, 90.0))
                    .then_after(Affine::translate(r.f(0.0, 50.0), 3.0));
                b.push_transform(t);
            }
            9 => {
                b.push_opacity(r.f(0.0, 1.0));
            }
            _ => {
                b.pop();
            }
        }
    }
    b.finish()
}

#[test]
fn generated_lists_round_trip() {
    for seed in 0..300u64 {
        let list = random_list(
            seed.wrapping_mul(0x9E37_79B9_7F4A_7C15),
            (seed % 60) as usize,
        );
        list.validate().unwrap();
        let bytes = encode(&list);
        let back = decode(&bytes).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        assert_eq!(back, list, "seed {seed}");
        assert_eq!(
            encode(&back),
            bytes,
            "seed {seed}: re-encoding changed the bytes"
        );
    }
}

#[test]
fn builder_deduplicates_fonts_and_images() {
    let mut b = DisplayListBuilder::new(10.0, 10.0);
    let (a, a2, bold) = (
        b.font(&noto(false)),
        b.font(&noto(false)),
        b.font(&noto(true)),
    );
    assert_eq!((a, a2, bold), (FontId(0), FontId(0), FontId(1)));
    let (i, i2) = (b.image("image/png", b"abc"), b.image("image/png", b"abc"));
    let (j, k) = (b.image("image/png", b"abd"), b.image("image/jpeg", b"abc"));
    assert_eq!(
        (i, i2, j, k),
        (ImageId(0), ImageId(0), ImageId(1), ImageId(2))
    );
    b.push_opacity(f32::NAN)
        .push_clip_rect(Rect::new(0.0, 0.0, 1.0, 1.0))
        .pop()
        .pop()
        .pop();
    assert_eq!(b.depth(), 0);
    let list = b.finish();
    assert_eq!(
        list.items,
        [
            Item::PushOpacity(1.0),
            Item::PushClip(Clip::Rect(Rect::new(0.0, 0.0, 1.0, 1.0))),
            Item::Pop,
            Item::Pop
        ]
    );
    assert_eq!(list.fonts.len(), 2);
    assert_eq!(list.images.len(), 3);
}

#[test]
fn css_font_matches_the_text_engine() {
    let mut f = noto(true);
    assert_eq!(css_font(&f, 12.0), "700 12px \"Noto Sans\"");
    f.italic = true;
    assert_eq!(css_font(&f, 7.15), "italic 700 7.15px \"Noto Sans\"");
}

/// The fixed list behind the golden file: one item of every kind, Vietnamese text, a dash,
/// a crop and nested states. Hand-written (no layout), so only a codec change moves it.
fn golden_list() -> DisplayList {
    let mut b = DisplayListBuilder::new(595.0, 842.0);
    b.fill_rect(Rect::new(0.0, 0.0, 595.0, 842.0), Rgba::WHITE);
    b.push_clip_rect(Rect::new(56.0, 56.0, 483.0, 730.0));
    let font = b.font(&noto(false));
    let bold = b.font(&noto(true));
    b.glyph_run(GlyphRun {
        font: bold,
        size: 16.0,
        color: Rgba::rgb(0x1F, 0x4E, 0x79),
        x: 56.0,
        y: 80.0,
        letter_spacing: 0.0,
        text: "Báo cáo".into(),
        glyphs: vec![
            RunGlyph {
                id: 37,
                x: 0.0,
                y: 0.0,
            },
            RunGlyph {
                id: 68,
                x: 10.5,
                y: 0.0,
            },
            RunGlyph {
                id: 82,
                x: 19.25,
                y: 0.0,
            },
        ],
    });
    b.glyph_run(GlyphRun {
        font,
        size: 11.0,
        color: Rgba::BLACK,
        x: 56.0,
        y: 100.0,
        letter_spacing: 0.5,
        text: "ệ".into(),
        glyphs: vec![
            RunGlyph {
                id: 72,
                x: 0.0,
                y: 0.0,
            },
            RunGlyph {
                id: 1020,
                x: 0.25,
                y: -1.5,
            },
        ],
    });
    b.fill_rect(Rect::new(56.0, 101.5, 40.0, 0.75), Rgba::BLACK);
    b.push_transform(Affine::translate(300.0, 400.0));
    b.push_opacity(0.5);
    b.fill_path(
        Path::ellipse(Rect::new(-40.0, -20.0, 80.0, 40.0)),
        FillRule::NonZero,
        Rgba::rgb(0, 112, 192),
    );
    b.pop();
    b.stroke_path(
        Path::new()
            .move_to(-50.0, 30.0)
            .quad_to(0.0, 60.0, 50.0, 30.0)
            .line_to(50.0, 40.0)
            .close(),
        Stroke {
            cap: LineCap::Round,
            join: LineJoin::Bevel,
            ..Stroke::new(1.5).with_dash(vec![4.0, 2.0], 1.0)
        },
        Rgba(0xC0000080),
    );
    b.pop();
    b.push_clip_path(
        Path::rect(Rect::new(100.0, 500.0, 200.0, 100.0)),
        FillRule::EvenOdd,
    );
    let img = b.image("image/jpeg", &[0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10]);
    b.draw_image(
        img,
        Rect::new(100.0, 500.0, 200.0, 100.0),
        Some(Rect::new(0.25, 0.0, 0.5, 1.0)),
    );
    b.draw_image(img, Rect::new(320.0, 500.0, 50.0, 25.0), None);
    b.stroke_rect(
        Rect::new(100.0, 500.0, 200.0, 100.0),
        Stroke::new(0.5),
        Rgba::BLACK,
    );
    b.finish()
}

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/display_v1.bin");

/// The encoder's output is pinned: a change to the bytes must bump [`VERSION`] (and
/// any decoder in another language). `AMBA_UPDATE_DISPLAY_GOLDEN=1` rewrites the file after a
/// deliberate change.
#[test]
fn golden_list_matches_the_fixture() {
    let bytes = encode(&golden_list());
    let path = std::path::Path::new(GOLDEN);
    if std::env::var_os("AMBA_UPDATE_DISPLAY_GOLDEN").is_some() || !path.exists() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, &bytes).unwrap();
    }
    assert!(bytes.len() < 4096);
    assert_eq!(
        std::fs::read(path).unwrap(),
        bytes,
        "display list bytes changed; see the test docs"
    );
    let back = decode(&bytes).unwrap();
    assert_eq!(back, golden_list());
    assert_eq!(back.items.len(), 17);
    // Spot checks of the layout described in the module docs.
    assert_eq!(&bytes[..4], &MAGIC);
    assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), VERSION_1);
    assert_eq!(f32::from_le_bytes(bytes[8..12].try_into().unwrap()), 595.0);
    assert_eq!(
        u32::from_le_bytes(bytes[HEADER_LEN..HEADER_LEN + 4].try_into().unwrap()),
        4,
        "strings"
    );
}

#[test]
fn rejects_foreign_newer_or_truncated_bytes() {
    let bytes = encode(&golden_list());
    assert_eq!(decode(b"nope"), Err(DisplayError::BadMagic));
    assert_eq!(decode(b""), Err(DisplayError::BadMagic));
    let mut v4 = bytes.clone();
    v4[4] = 4;
    assert_eq!(decode(&v4), Err(DisplayError::UnsupportedVersion(4)));
    // Version 2 expects the regions section after the items.
    let mut v2 = bytes.clone();
    v2[4] = 2;
    assert!(matches!(decode(&v2), Err(DisplayError::Malformed(_))));
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(matches!(decode(&trailing), Err(DisplayError::Malformed(m)) if m.contains("trailing")));
    // Every proper prefix fails cleanly.
    for n in 0..bytes.len() {
        assert!(decode(&bytes[..n]).is_err(), "prefix of {n} bytes decoded");
    }
}

/// Bytes of a list whose only content is `items` (already encoded), with no resources.
fn raw(items: &[&[u8]]) -> Vec<u8> {
    let mut b = MAGIC.to_vec();
    b.extend_from_slice(&VERSION_1.to_le_bytes());
    b.extend_from_slice(&0u16.to_le_bytes());
    b.extend_from_slice(&10f32.to_le_bytes());
    b.extend_from_slice(&10f32.to_le_bytes());
    for _ in 0..3 {
        b.extend_from_slice(&0u32.to_le_bytes()); // strings, fonts, images
    }
    b.extend_from_slice(&(items.len() as u32).to_le_bytes());
    for i in items {
        b.extend_from_slice(i);
    }
    b
}

#[test]
fn rejects_malformed_content() {
    assert!(decode(&raw(&[])).is_ok());
    let err = |b: Vec<u8>| decode(&b).unwrap_err();
    assert!(
        matches!(err(raw(&[&[op::POP]])), DisplayError::Invalid(m) if m.contains("pop without"))
    );
    let mut push = vec![op::PUSH_OPACITY];
    push.extend_from_slice(&0.5f32.to_le_bytes());
    assert!(matches!(err(raw(&[&push])), DisplayError::Invalid(m) if m.contains("never popped")));
    let mut too_opaque = vec![op::PUSH_OPACITY];
    too_opaque.extend_from_slice(&1.5f32.to_le_bytes());
    assert!(matches!(
        err(raw(&[&too_opaque, &[op::POP]])),
        DisplayError::Invalid(_)
    ));
    assert!(matches!(err(raw(&[&[0]])), DisplayError::Malformed(m) if m.contains("opcode")));
    assert!(matches!(err(raw(&[&[99]])), DisplayError::Malformed(m) if m.contains("opcode")));
    let mut nan = vec![op::FILL_RECT];
    for v in [0.0, f32::NAN, 1.0, 1.0] {
        nan.extend_from_slice(&v.to_le_bytes());
    }
    nan.extend_from_slice(&0u32.to_le_bytes());
    assert!(matches!(err(raw(&[&nan])), DisplayError::Malformed(m) if m.contains("non-finite")));
    // A glyph run naming font 0 when the font table is empty; its text index is also bad.
    let mut run = vec![op::GLYPHS];
    run.extend_from_slice(&0u32.to_le_bytes());
    run.extend_from_slice(&12.0f32.to_le_bytes());
    run.extend_from_slice(&0u32.to_le_bytes());
    for v in [0.0f32, 0.0, 0.0] {
        run.extend_from_slice(&v.to_le_bytes());
    }
    run.extend_from_slice(&0u32.to_le_bytes());
    run.extend_from_slice(&0u32.to_le_bytes());
    assert!(matches!(err(raw(&[&run])), DisplayError::Malformed(m) if m.contains("string index")));
    // An image with an out-of-range id.
    let mut img = vec![op::IMAGE];
    img.extend_from_slice(&3u32.to_le_bytes());
    for v in [0.0f32, 0.0, 1.0, 1.0] {
        img.extend_from_slice(&v.to_le_bytes());
    }
    img.push(0);
    assert!(matches!(err(raw(&[&img])), DisplayError::Invalid(m) if m.contains("image id")));
    // Bad enum values inside a path and a stroke.
    let mut path = vec![op::FILL_PATH, 0, 0, 0, 255, 2];
    path.extend_from_slice(&0u32.to_le_bytes());
    assert!(matches!(err(raw(&[&path])), DisplayError::Malformed(m) if m.contains("fill rule")));
    let mut verb = vec![op::FILL_PATH, 0, 0, 0, 255, 0];
    verb.extend_from_slice(&1u32.to_le_bytes());
    verb.push(9);
    assert!(matches!(err(raw(&[&verb])), DisplayError::Malformed(m) if m.contains("verb")));
}

#[test]
fn huge_counts_are_rejected_before_allocating() {
    // Item count u32::MAX with no items following.
    let mut b = raw(&[]);
    let n = b.len();
    b[n - 4..].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(decode(&b), Err(DisplayError::Malformed(m)) if m.contains("too large")));
    // String count just under the cap but far more than the input holds.
    let mut s = raw(&[]);
    s[HEADER_LEN..HEADER_LEN + 4].copy_from_slice(&(MAX_COUNT - 1).to_le_bytes());
    assert!(decode(&s).is_err());
    // A glyph run claiming a million glyphs.
    let list = DisplayList {
        width: 1.0,
        height: 1.0,
        fonts: vec![noto(false)],
        items: vec![Item::Glyphs(GlyphRun {
            font: FontId(0),
            size: 1.0,
            color: Rgba::BLACK,
            x: 0.0,
            y: 0.0,
            letter_spacing: 0.0,
            text: String::new(),
            glyphs: vec![],
        })],
        ..DisplayList::default()
    };
    let mut bytes = encode(&list);
    let n = bytes.len();
    bytes[n - 4..].copy_from_slice(&MAX_RUN.to_le_bytes());
    assert!(decode(&bytes).is_err());
}

#[test]
fn deep_nesting_is_capped() {
    let mut items = vec![Item::PushOpacity(1.0); MAX_DEPTH + 1];
    items.extend(vec![Item::Pop; MAX_DEPTH + 1]);
    let list = DisplayList {
        width: 1.0,
        height: 1.0,
        items,
        ..DisplayList::default()
    };
    assert!(
        matches!(decode(&encode(&list)), Err(DisplayError::Invalid(m)) if m.contains("too deep"))
    );
}

/// Mutated bytes (flipped bytes, overwritten counts) never panic the decoder, and whatever it
/// accepts is valid and re-encodes losslessly.
#[test]
fn mutated_bytes_never_panic() {
    let mut r = Rng(0xD1CE_F00D);
    let base = [encode(&golden_list()), encode(&random_list(7, 40))];
    for i in 0..4000 {
        let mut b = base[i % 2].clone();
        for _ in 0..1 + r.below(4) {
            let at = r.below(b.len() as u64) as usize;
            b[at] = match r.below(4) {
                0 => 0xFF,
                1 => 0,
                _ => r.next() as u8,
            };
        }
        if let Ok(list) = decode(&b) {
            list.validate().unwrap();
            assert_eq!(decode(&encode(&list)).unwrap(), list);
        }
    }
}

/// The golden list plus one hit region of every location kind (format version 2).
fn golden_regions_list() -> DisplayList {
    let mut list = golden_list();
    let mut b = DisplayListBuilder::new(list.width, list.height);
    b.region(
        Rect::new(0.0, 0.0, 595.0, 842.0),
        Location::Page { index: 0 },
    )
    .region(
        Rect::new(56.0, 64.0, 200.0, 20.0),
        Location::TextSpan {
            paragraph: 0,
            start: 0,
            end: 7,
        },
    )
    .region(
        Rect::new(56.0, 90.0, 40.0, 12.0),
        Location::Cells {
            sheet: "Bảng 1".into(),
            range: "B12:D20".into(),
        },
    )
    .region(
        Rect::new(260.0, 380.0, 80.0, 40.0),
        Location::Slide {
            index: 2,
            shape: Some("7".into()),
        },
    )
    .region(
        Rect::new(300.0, 400.0, 10.0, 10.0),
        Location::Slide {
            index: 2,
            shape: None,
        },
    );
    list.regions = b.finish().regions;
    list
}

const GOLDEN_V2: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/display_v2.bin");
/// Bytes of the regions section of [`golden_regions_list`] after its count (5 regions).
const V2_REGION_BYTES: usize = 21 + 29 + 25 + 26 + 22;

/// Lists with regions encode as version 2 (pinned like the v1 golden file); lists without
/// them still encode as the v1 golden file.
#[test]
fn regions_encode_as_version_2_and_round_trip() {
    let list = golden_regions_list();
    list.validate().unwrap();
    let bytes = encode(&list);
    let path = std::path::Path::new(GOLDEN_V2);
    if std::env::var_os("AMBA_UPDATE_DISPLAY_GOLDEN").is_some() || !path.exists() {
        std::fs::write(path, &bytes).unwrap();
    }
    assert_eq!(
        std::fs::read(path).unwrap(),
        bytes,
        "display list v2 bytes changed; see the test docs"
    );
    assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), VERSION_2);
    let v1 = encode(&golden_list());
    assert_eq!(u16::from_le_bytes([v1[4], v1[5]]), VERSION_1);
    assert_eq!(decode(&bytes).unwrap(), list);
    let count_at = bytes.len() - V2_REGION_BYTES - 4;
    assert_eq!(
        u32::from_le_bytes(bytes[count_at..count_at + 4].try_into().unwrap()),
        5
    );
    for n in 0..bytes.len() {
        assert!(decode(&bytes[..n]).is_err(), "prefix of {n} bytes decoded");
    }
    // Read as version 1, the regions section is trailing bytes: rejected, never misread.
    let mut as_v1 = bytes.clone();
    as_v1[4] = 1;
    assert!(matches!(decode(&as_v1), Err(DisplayError::Malformed(m)) if m.contains("trailing")));
    // JSON leaves `regions` out of lists without any.
    assert!(!serde_json::to_string(&golden_list())
        .unwrap()
        .contains("regions"));
}

#[test]
fn hit_finds_the_topmost_region() {
    let list = golden_regions_list();
    assert_eq!(
        list.hit(305.0, 405.0),
        Some(&Location::Slide {
            index: 2,
            shape: None
        })
    );
    assert_eq!(
        list.hit(270.0, 390.0),
        Some(&Location::Slide {
            index: 2,
            shape: Some("7".into())
        })
    );
    assert_eq!(
        list.hit(60.0, 95.0),
        Some(&Location::Cells {
            sheet: "Bảng 1".into(),
            range: "B12:D20".into()
        })
    );
    assert_eq!(list.hit(10.0, 10.0), Some(&Location::Page { index: 0 }));
    // Right and bottom edges belong to what is beyond them.
    assert_eq!(list.hit(256.0, 70.0), Some(&Location::Page { index: 0 }));
    assert_eq!(list.hit(595.0, 10.0), None);
    assert_eq!(DisplayList::default().hit(0.0, 0.0), None);
}

#[test]
fn bad_regions_are_rejected() {
    let mut list = golden_regions_list();
    list.regions[1].rect.w = f32::NAN;
    assert!(matches!(list.validate(), Err(DisplayError::Invalid(m)) if m.contains("region 1")));
    assert!(decode(&encode(&list)).is_err());
    let mut list = golden_regions_list();
    list.regions[0].rect.h = -1.0;
    assert!(list.validate().is_err());
    let good = encode(&golden_regions_list());
    let first_kind = good.len() - V2_REGION_BYTES + 16;
    let mut bad = good.clone();
    assert_eq!(bad[first_kind], 1, "page kind of the first region");
    bad[first_kind] = 9;
    assert!(matches!(decode(&bad), Err(DisplayError::Malformed(m)) if m.contains("location kind")));
}
