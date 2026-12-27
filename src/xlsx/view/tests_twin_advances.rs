//! The advance tables against the bundled files, and what they give against the text engine.

use super::*;
use crate::fonts::METRIC_COMPATIBLE_TTFS;
use std::fmt::Write as _;

const FAMILIES: [&str; 5] = [
    "Calibri",
    "Cambria",
    "Arial",
    "Times New Roman",
    "Courier New",
];

/// What the tables cover: Latin, Vietnamese, combining marks, punctuation and currency.
fn covered() -> Vec<char> {
    let ranges = [
        0x20..=0x7e,
        0xa0..=0x17f,
        0x1a0..=0x1a1,
        0x1af..=0x1b0,
        0x300..=0x303,
        0x306..=0x306,
        0x309..=0x309,
        0x31b..=0x31b,
        0x323..=0x323,
        0x1ea0..=0x1ef9,
        0x2010..=0x2015,
        0x2018..=0x201e,
        0x2020..=0x2022,
        0x2026..=0x2026,
        0x2030..=0x2030,
        0x2039..=0x203a,
        0x20ab..=0x20ac,
        0x2122..=0x2122,
        0x2212..=0x2212,
    ];
    ranges
        .into_iter()
        .flatten()
        .filter_map(char::from_u32)
        .collect()
}

/// The faces in the order of [`FACES`]: regular, bold, italic, bold italic of each family, then
/// Noto Sans and its bold.
fn faces() -> Vec<rustybuzz::Face<'static>> {
    let face = |data: &'static [u8]| rustybuzz::Face::from_slice(data, 0).unwrap();
    let mut faces: Vec<_> = METRIC_COMPATIBLE_TTFS.iter().map(|d| face(d)).collect();
    faces.push(face(crate::fonts::NOTO_SANS_TTF));
    let mut bold = face(crate::fonts::NOTO_SANS_TTF);
    bold.set_variations(&[rustybuzz::Variation {
        tag: ttf_parser::Tag::from_bytes(b"wght"),
        value: 700.0,
    }]);
    faces.push(bold);
    faces
}

/// The advance in the file.
fn in_file(face: &rustybuzz::Face<'_>, c: char) -> u16 {
    face.glyph_index(c)
        .and_then(|g| face.glyph_hor_advance(g))
        .unwrap_or(NO_GLYPH)
}

fn font(name: &str, size: f64, style: usize) -> Font {
    Font {
        name: name.into(),
        size,
        bold: style & 1 == 1,
        italic: style & 2 == 2,
        ..Font::default()
    }
}

/// `twin_tables.rs` as the bundled files give it.
fn generated() -> String {
    let faces = faces();
    let same = |c: char, base: char| {
        faces.iter().enumerate().all(|(i, f)| {
            (i / 4 == CALADEA && caladea_lacks(c)) || in_file(f, base) == in_file(f, c)
        })
    };
    let chars: Vec<char> = covered()
        .into_iter()
        .filter(|&c| !base_letter(c).is_some_and(|b| same(c, b)))
        .collect();
    let list = |out: &mut String, numbers: &[u16]| {
        let mut line = String::from("   ");
        for n in numbers {
            let n = format!(" {n},");
            if line.len() + n.len() > 100 {
                writeln!(out, "{line}").unwrap();
                line = String::from("   ");
            }
            line += &n;
        }
        writeln!(out, "{line}").unwrap();
    };
    let mut out = String::from(
        "//! Printed by the test `print_tables` from the files in `fonts/`; do not edit by hand.\n",
    );
    let n = chars.len();
    write!(
        out,
        "\n/// The characters of each table, ascending; 65535 in a table: no glyph.\n#[rustfmt::skip]\npub(super) const CHARS: [u16; {n}] = [\n"
    )
    .unwrap();
    list(
        &mut out,
        &chars.iter().map(|&c| c as u16).collect::<Vec<_>>(),
    );
    out += "];\n";
    let mut tables: Vec<Vec<u16>> = Vec::new();
    let mut of_face = Vec::new();
    for face in &faces {
        let table: Vec<u16> = chars.iter().map(|&c| in_file(face, c)).collect();
        let at = tables.iter().position(|t| *t == table).unwrap_or_else(|| {
            tables.push(table);
            tables.len() - 1
        });
        of_face.push((face.units_per_em() as u16, at));
    }
    for (i, table) in tables.iter().enumerate() {
        write!(out, "\n#[rustfmt::skip]\nstatic T{i}: [u16; {n}] = [\n").unwrap();
        list(&mut out, table);
        out += "];\n";
    }
    out += "\n/// Units per em and advances: Carlito, Caladea, Liberation Sans, Serif and Mono, each\n/// regular, bold, italic and bold italic; then Noto Sans, regular and bold.\npub(super) static FACES: [super::Face; 22] = [\n";
    for (em, at) in of_face {
        writeln!(out, "    ({em}, &T{at}),").unwrap();
    }
    out += "];\n";
    out
}

/// Writes the tables again: `cargo test --lib print_tables -- --ignored --nocapture`.
#[test]
#[ignore = "prints twin_tables.rs"]
fn print_tables() {
    println!("{}", generated());
}

#[test]
fn the_tables_are_those_of_the_files() {
    assert!(
        generated() == include_str!("twin_tables.rs").replace("\r\n", "\n"),
        "twin_tables.rs differs from what print_tables prints"
    );
    for (i, face) in faces().iter().take(NOTO).enumerate() {
        let twin = Twin::of(&font(FAMILIES[i / 4], 11.0, i % 4)).unwrap();
        assert_eq!(i32::from(twin.em()), face.units_per_em());
        for c in covered() {
            let want = match in_file(face, c) {
                NO_GLYPH => Glyph::Missing,
                a => Glyph::Advance(a),
            };
            assert_eq!(twin.glyph(c), want, "face {i}, {c:?}");
        }
    }
}
