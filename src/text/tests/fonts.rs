//! Font resolution: aliases, fallback families, per-character fallback.

use super::*;
use crate::text::font_class::partial_family;

#[test]
fn partial_family_drops_vendor_words_but_never_matches_a_generic_word() {
    let known = |f: &str| ["Charter", "Gill Sans", "Times New Roman", "Sans"].contains(&f);
    let m = |f: &str| partial_family(f, known);
    assert_eq!(m("Bitstream Charter").as_deref(), Some("Charter"));
    assert_eq!(m("Charter BT").as_deref(), Some("Charter"));
    assert_eq!(m("Gill Sans MT").as_deref(), Some("Gill Sans"));
    assert_eq!(m("Times New Roman Cyr").as_deref(), Some("Times New Roman"));
    assert_eq!(m("Open Sans"), None);
    assert_eq!(m("Charter"), None);
}

#[test]
fn table_class_reads_family_pitch_then_panose() {
    assert_eq!(
        table_class("roman", "variable", None),
        Some("Liberation Serif")
    );
    assert_eq!(table_class("swiss", "", None), Some("Liberation Sans"));
    assert_eq!(table_class("modern", "", None), Some("Liberation Mono"));
    assert_eq!(table_class("roman", "fixed", None), Some("Liberation Mono"));
    let panose = |p| table_class("auto", "variable", Some(p));
    assert_eq!(panose("020B0604020202020204"), Some("Liberation Sans"));
    assert_eq!(panose("02020603050405020304"), Some("Liberation Serif"));
    assert_eq!(panose("020B0609020202020204"), Some("Liberation Mono"));
    assert_eq!(panose("05050102010706020507"), None);
    assert_eq!(table_class("script", "variable", None), None);
    assert_eq!(table_class("auto", "default", None), None);
}

#[cfg(feature = "bundled-fonts")]
#[test]
fn a_family_its_name_contains_resolves_before_the_name_hints() {
    let mut lib = lib();
    let caladea = lib.resolve("Caladea", false, false).unwrap().face;
    lib.add_fake_system_face(caladea, "Gill Sans");
    lib.add_fake_system_face(caladea, "Charter");
    assert_eq!(
        lib.resolve("Gill Sans MT", false, false).unwrap().family,
        "Gill Sans"
    );
    assert_eq!(
        lib.resolve("Bitstream Charter", true, false)
            .unwrap()
            .family,
        "Charter"
    );
    // A metric family named inside a longer name keeps its metric twin.
    assert_eq!(
        lib.resolve("Times New Roman Cyr", false, false)
            .unwrap()
            .family,
        "Liberation Serif"
    );
    assert!(lib.resolves_by_name("Charter BT") && lib.resolves_by_name("Georgia"));
    assert!(!lib.resolves_by_name("Quillon Book"));
    // StarOffice's metric twins and the old Windows bitmap fonts.
    for (fam, twin) in [
        ("Thorndale AMT", "Liberation Serif"),
        ("Albany AMT", "Liberation Sans"),
        ("Cumberland AMT", "Liberation Mono"),
        ("Helv", "Liberation Sans"),
        ("Tms Rmn", "Liberation Serif"),
    ] {
        assert_eq!(
            lib.resolve(fam, false, false).unwrap().family,
            twin,
            "{fam}"
        );
    }
}

#[test]
fn bundled_faces_are_stable() {
    let lib = lib();
    let n = if cfg!(feature = "bundled-fonts") {
        22
    } else {
        2
    };
    assert_eq!(lib.len(), n);
    let noto = lib.face_info(FaceId(0)).unwrap();
    assert_eq!(
        (
            noto.family.as_str(),
            noto.weight,
            noto.variable_weight,
            noto.system
        ),
        ("Noto Sans", 400, true, false)
    );
    let fira = lib.face_info(FaceId(1)).unwrap();
    assert_eq!(
        (fira.family.as_str(), fira.weight, fira.variable_weight),
        ("Fira Mono", 500, false)
    );
    assert!(lib.has_family("noto sans"));
    assert_eq!(lib.has_family("Carlito"), cfg!(feature = "bundled-fonts"));
    assert_eq!(lib.has_family("caladea"), cfg!(feature = "bundled-fonts"));
    for fam in ["Liberation Sans", "liberation serif", "Liberation Mono"] {
        assert_eq!(
            lib.has_family(fam),
            cfg!(feature = "bundled-fonts"),
            "{fam}"
        );
    }
    // One library can serve layout threads.
    fn shareable<T: Send + Sync>(_: &T) {}
    shareable(&lib);
}

#[cfg(feature = "bundled-fonts")]
#[test]
fn metric_compatible_faces_load_in_a_fixed_order() {
    let lib = lib();
    let faces: Vec<(String, u16, bool, bool)> = (2..22)
        .map(|i| lib.face_info(FaceId(i)).unwrap())
        .map(|f| (f.family.clone(), f.weight, f.italic, f.variable_weight))
        .collect();
    let want = |fam: &str| {
        [(400, false), (700, false), (400, true), (700, true)]
            .map(|(w, i)| (fam.to_string(), w, i, false))
    };
    // New faces are appended, so the ids of the earlier ones never move.
    assert_eq!(faces[..4], want("Carlito"));
    assert_eq!(faces[4..8], want("Caladea"));
    assert_eq!(faces[8..12], want("Liberation Sans"));
    assert_eq!(faces[12..16], want("Liberation Serif"));
    assert_eq!(faces[16..], want("Liberation Mono"));
}

#[cfg(feature = "bundled-fonts")]
#[test]
fn calibri_and_cambria_resolve_to_real_styles_of_their_twins() {
    let lib = lib();
    for (family, twin, first) in [
        ("Calibri", "Carlito", 2),
        ("calibri light", "Carlito", 2),
        ("Cambria", "Caladea", 6),
    ] {
        for (k, (bold, italic)) in [(false, false), (true, false), (false, true), (true, true)]
            .into_iter()
            .enumerate()
        {
            let r = lib.resolve(family, bold, italic).unwrap();
            assert_eq!(r.family, twin, "{family}");
            assert_eq!(
                r.face,
                FaceId(first + k as u32),
                "{family} bold={bold} italic={italic}"
            );
            assert!(
                !r.synthetic_bold && !r.synthetic_italic && r.wght.is_none(),
                "{family}: {r:?}"
            );
            assert_eq!((r.weight, r.italic), (if bold { 700 } else { 400 }, italic));
        }
    }
    // Families without a metric twin take the twin of their class, or Noto Sans.
    assert_eq!(
        lib.resolve("Verdana", false, false).unwrap().family,
        "Liberation Sans"
    );
    assert_eq!(
        lib.resolve("Tahoma", true, false).unwrap().family,
        "Liberation Sans"
    );
    assert_eq!(
        lib.resolve("Wingdings", false, false).unwrap().family,
        "Noto Sans"
    );
    let span_font = |text: &str, fam: &str| {
        layout_paragraph(
            &lib,
            &Paragraph::plain(text, RunStyle::new(fam, 11.0)),
            400.0,
        )
        .unwrap()
    };
    assert_eq!(
        span_font("x", "Calibri").lines[0].spans[0].css_font(),
        "400 11px \"Carlito\""
    );
}

#[cfg(feature = "bundled-fonts")]
#[test]
fn carlito_has_calibri_advance_widths() {
    // Advance widths in font units (2048 per em). Compared once against Calibri's own `hmtx`
    // (TASK-770): 2,109 of the 2,111 code points both fonts map have the same advance (the
    // two others are "ƒ" and "ɪ"), and the OS/2 win ascent/descent are equal (1950/550).
    let lib = lib();
    let carlito = lib.face(FaceId(2), None).unwrap();
    assert_eq!(carlito.units_per_em(), 2048);
    let adv = |c: char| {
        carlito
            .glyph_hor_advance(carlito.glyph_index(c).unwrap())
            .unwrap()
    };
    // Digits are tabular, 1038 units (Excel's 7 px maximum digit width at 11 pt, 96 DPI).
    for d in '0'..='9' {
        assert_eq!(adv(d), 1038, "{d}");
    }
    assert_eq!(adv(' '), 463);
    let mdw_px = 1038.0 * (11.0 * 96.0 / 72.0) / 2048.0;
    assert_eq!(f64::round(mdw_px), 7.0);
}

#[cfg(feature = "bundled-fonts")]
#[test]
fn vietnamese_coverage_of_the_twins() {
    let lib = lib();
    // Every precomposed Vietnamese letter (both cases, 134 with tone marks plus ă â ê ô ơ ư đ).
    let letters: String = "aăâeêioôơuưy"
        .chars()
        .flat_map(|b| {
            ["", "\u{300}", "\u{301}", "\u{303}", "\u{309}", "\u{323}"]
                .map(move |m| format!("{b}{m}"))
        })
        .chain(["đ".to_string()])
        .collect();
    let all = format!("{letters}{}", letters.to_uppercase());
    let fams = |fam: &str| -> Vec<String> {
        let l = layout_paragraph(
            &lib,
            &Paragraph::plain(&all, RunStyle::new(fam, 11.0)),
            1.0e6,
        )
        .unwrap();
        assert!(l.lines[0]
            .spans
            .iter()
            .flat_map(|s| &s.glyphs)
            .all(|g| g.id != 0));
        l.lines[0]
            .spans
            .iter()
            .map(|s| s.font.family.clone())
            .collect()
    };
    assert_eq!(
        fams("Calibri"),
        ["Carlito"],
        "Carlito covers all of Vietnamese"
    );
    // Caladea lacks ơ, ư and the Latin Extended Additional letters: Noto Sans fills them in.
    let cambria = fams("Cambria");
    assert!(
        cambria.contains(&"Caladea".to_string()) && cambria.contains(&"Noto Sans".to_string()),
        "{cambria:?}"
    );
    let l = layout_paragraph(
        &lib,
        &Paragraph::plain("Việt Nam", RunStyle::new("Cambria", 11.0)),
        400.0,
    )
    .unwrap();
    let spans: Vec<(&str, &str)> = l.lines[0]
        .spans
        .iter()
        .map(|s| (s.text.as_str(), s.font.family.as_str()))
        .collect();
    assert_eq!(
        spans,
        [("Vi", "Caladea"), ("ệ", "Noto Sans"), ("t Nam", "Caladea")]
    );
    // The fallback letter does not make the line taller (TASK-820): the line has the run's
    // own font metrics, as Word and ONLYOFFICE lay out. Caladea: (950 + 222) / 1000 em.
    assert!(
        (l.lines[0].height - 11.0 * 1.172).abs() < 0.01,
        "{}",
        l.lines[0].height
    );
}

#[test]
fn office_families_resolve_through_aliases_then_fallback() {
    let mut lib = lib();
    for (from, to) in DEFAULT_ALIASES {
        assert_eq!(lib.alias(from), Some(*to));
    }
    assert_eq!(lib.alias("calibri"), Some("Carlito"), "case-insensitive");
    let calibri = if cfg!(feature = "bundled-fonts") {
        "Carlito"
    } else {
        "Noto Sans"
    };
    assert_eq!(
        lib.resolve("Calibri", false, false).unwrap().family,
        calibri
    );
    let arial = if cfg!(feature = "bundled-fonts") {
        "Liberation Sans"
    } else {
        "Noto Sans"
    };
    assert_eq!(lib.resolve("Arial", false, false).unwrap().family, arial);
    assert_eq!(
        lib.resolve("Unknown Family", false, false).unwrap().family,
        "Noto Sans"
    );
    assert_eq!(
        lib.resolve("FIRA MONO", false, false).unwrap().family,
        "Fira Mono"
    );
    // A loaded face of the requested family wins over an ordinary (class or caller) alias.
    lib.set_alias("Fira Mono", "Noto Sans");
    assert_eq!(
        lib.resolve("Fira Mono", false, false).unwrap().family,
        "Fira Mono"
    );
    // An alias to a loaded family wins over the fallback.
    lib.set_alias("Courier New", "Fira Mono");
    assert_eq!(
        lib.resolve("Courier New", false, false).unwrap().family,
        "Fira Mono"
    );
    let l = layout_paragraph(
        &lib,
        &Paragraph::plain("x", RunStyle::new("Courier New", 10.0)),
        100.0,
    )
    .unwrap();
    assert_eq!(l.lines[0].spans[0].font.family, "Fira Mono");
    // The fallback list itself is configurable.
    lib.set_fallback(&["Fira Mono"]);
    assert_eq!(
        lib.resolve("Unknown Family", false, false).unwrap().family,
        "Fira Mono"
    );
}

/// Resolution order with system fonts (TASK-784): metric twin, then the installed family,
/// then the class twin, then Noto Sans. "Installed" faces are renamed copies of bundled
/// faces marked as system faces, so the test does not depend on the machine.
#[cfg(feature = "bundled-fonts")]
#[test]
fn metric_twins_beat_installed_fonts_and_missing_families_take_their_class() {
    let mut lib = lib();
    let fira = FaceId(1);
    let fake_calibri = lib.add_fake_system_face(fira, "Calibri");
    let fake_times = lib.add_fake_system_face(fira, "Times New Roman");
    let georgia = lib.add_fake_system_face(fira, "Georgia");
    let fake_noto = lib.add_fake_system_face(fira, "Noto Sans");
    assert!(lib.face_info(fake_calibri).unwrap().system);
    assert!(lib.has_family("Calibri") && lib.has_family("times new roman"));

    // 1. Metric twins win over an installed original.
    for (fam, twin) in [
        ("Calibri", "Carlito"),
        ("calibri light", "Carlito"),
        ("Cambria", "Caladea"),
        ("Arial", "Liberation Sans"),
        ("Helvetica", "Liberation Sans"),
        ("Times New Roman", "Liberation Serif"),
        ("Times", "Liberation Serif"),
        ("Courier New", "Liberation Mono"),
        ("Courier", "Liberation Mono"),
    ] {
        for (bold, italic) in [(false, false), (true, true)] {
            let r = lib.resolve(fam, bold, italic).unwrap();
            assert_eq!(r.family, twin, "{fam}");
            assert!(r.face != fake_calibri && r.face != fake_times);
        }
    }
    // 2. Another installed family is used as itself, before its class twin.
    let r = lib.resolve("Georgia", false, false).unwrap();
    assert_eq!((r.face, r.family.as_str()), (georgia, "Georgia"));
    // A bundled family keeps its bundled face over an installed copy.
    let r = lib.resolve("Noto Sans", false, false).unwrap();
    assert_eq!(r.face, FaceId(0));
    assert_ne!(r.face, fake_noto);

    // 3. Families that are not installed take the twin of their class.
    for (fam, twin) in [
        ("Garamond", "Liberation Serif"),
        ("Book Antiqua", "Liberation Serif"),
        ("Palatino Linotype", "Liberation Serif"),
        (".VnTime", "Liberation Serif"),
        (".VnTimeH", "Liberation Serif"),
        ("VNI-Times", "Liberation Serif"),
        ("VNtimes new roman", "Liberation Serif"),
        ("Times New Roman PS", "Liberation Serif"),
        (".VnCentury Schoolbook", "Liberation Serif"),
        ("Cambria Math", "Caladea"),
        ("Tahoma", "Liberation Sans"),
        ("Segoe UI", "Liberation Sans"),
        ("Aptos", "Liberation Sans"),
        (".VnArial", "Liberation Sans"),
        ("VNI-Helve", "Liberation Sans"),
        ("Microsoft Sans Serif", "Liberation Sans"),
        ("Consolas", "Liberation Mono"),
        ("Lucida Console", "Liberation Mono"),
        ("Lucida Sans Typewriter", "Liberation Mono"),
        ("JetBrains Mono", "Liberation Mono"),
    ] {
        assert_eq!(
            lib.resolve(fam, false, false).unwrap().family,
            twin,
            "{fam}"
        );
    }
    // A name that says nothing about its class is not guessed.
    assert_eq!(class_substitute("Monotype Corsiva"), None);
    assert_eq!(class_substitute("Wingdings"), None);

    // 4. Anything else falls back to Noto Sans.
    assert_eq!(
        lib.resolve("Unknown Family", false, false).unwrap().family,
        "Noto Sans"
    );

    // System faces are never per-character fallback: "ư" (missing from Fira Mono) comes from
    // the bundled faces, not from the renamed system copies.
    let chain = lib.fallback_chain(FaceId(1), false, false);
    assert!(chain.iter().all(|f| !lib.face_info(*f).unwrap().system));
    let l = layout_paragraph(
        &lib,
        &Paragraph::plain("ư", RunStyle::new("Georgia", 10.0)),
        100.0,
    )
    .unwrap();
    assert_eq!(l.lines[0].spans[0].font.family, "Noto Sans");

    // `set_alias` turns a metric alias into an ordinary one: the installed font wins again.
    lib.set_alias("Calibri", "Carlito");
    assert_eq!(
        lib.resolve("Calibri", false, false).unwrap().face,
        fake_calibri
    );
    lib.set_metric_alias("Georgia", "Liberation Serif");
    assert_eq!(
        lib.resolve("Georgia", false, false).unwrap().family,
        "Liberation Serif"
    );
}

#[test]
fn missing_glyphs_fall_back_per_character() {
    let lib = lib();
    // Fira Mono has no Vietnamese letters beyond the Latin-1/Extended-A ones: "ố", "ế", "ư",
    // "ợ" come from Noto Sans, the rest stays mono; adjacent fallback graphemes share a span.
    let l = layout_paragraph(
        &lib,
        &Paragraph::plain("Mã số thuế: được", RunStyle::new("Fira Mono", 10.0)),
        400.0,
    )
    .unwrap();
    let spans: Vec<(&str, &str)> = l.lines[0]
        .spans
        .iter()
        .map(|s| (s.text.as_str(), s.font.family.as_str()))
        .collect();
    assert_eq!(
        spans,
        [
            ("Mã s", "Fira Mono"),
            ("ố", "Noto Sans"),
            (" thu", "Fira Mono"),
            ("ế", "Noto Sans"),
            (": đ", "Fira Mono"),
            ("ượ", "Noto Sans"),
            ("c", "Fira Mono")
        ]
    );
    assert!(l.lines[0]
        .spans
        .iter()
        .flat_map(|s| &s.glyphs)
        .all(|g| g.id != 0));
    // The other way: Noto Sans has no "→"; Fira Mono (a later face of the library) has it.
    let l = layout_paragraph(&lib, &Paragraph::plain("A → B", noto(10.0)), 400.0).unwrap();
    let fams: Vec<&str> = l.lines[0]
        .spans
        .iter()
        .map(|s| s.font.family.as_str())
        .collect();
    assert_eq!(fams, ["Noto Sans", "Fira Mono", "Noto Sans"]);
}

#[test]
fn cjk_without_a_cjk_face_draws_notdef() {
    let lib = lib();
    let l = layout_paragraph(&lib, &Paragraph::plain("Tổng 中文 cộng", noto(10.0)), 400.0).unwrap();
    let ln = &l.lines[0];
    let cjk: Vec<&Glyph> = ln
        .spans
        .iter()
        .flat_map(|s| &s.glyphs)
        .filter(|g| l.text[g.cluster..].starts_with(['中', '文']))
        .collect();
    assert_eq!(cjk.len(), 2);
    assert!(cjk.iter().all(|g| g.id == 0 && g.advance > 1.0), "{cjk:?}");
    // The rest of the line is unaffected, and nothing breaks inside the CJK.
    assert!(
        ln.spans
            .iter()
            .flat_map(|s| &s.glyphs)
            .filter(|g| g.id == 0)
            .count()
            == 2
    );
    assert_eq!(l.lines.len(), 1);
    // CJK allows a break between any two ideographs (UAX #14 class ID).
    let narrow =
        layout_paragraph(&lib, &Paragraph::plain("中文中文中文", noto(10.0)), 25.0).unwrap();
    assert!(narrow.lines.len() >= 2);
}

#[cfg(feature = "fallback-fonts")]
#[test]
fn a_caller_supplied_face_joins_the_fallback_chain() {
    let mut lib = FontLibrary::new();
    let ids = lib.add_static_font(crate::fonts::FIRA_MONO_TTF);
    assert_eq!(ids, [FaceId(0)]);
    assert!(lib.add_font_data(b"not a font".to_vec()).is_empty());
    // Only Fira Mono: Vietnamese "ư" has no face and draws .notdef from the primary face.
    let l = layout_paragraph(
        &lib,
        &Paragraph::plain("ư", RunStyle::new("Calibri", 10.0)),
        100.0,
    )
    .unwrap();
    let sp = &l.lines[0].spans[0];
    assert_eq!(sp.font.family, "Fira Mono");
    assert_eq!(sp.glyphs[0].id, 0);
    lib.add_static_font(crate::fonts::NOTO_SANS_TTF);
    let l = layout_paragraph(
        &lib,
        &Paragraph::plain("ư", RunStyle::new("Calibri", 10.0)),
        100.0,
    )
    .unwrap();
    assert_eq!(l.lines[0].spans[0].font.family, "Noto Sans");
    assert_ne!(l.lines[0].spans[0].glyphs[0].id, 0);
}

#[cfg(feature = "bundled-fonts")]
#[test]
fn arial_times_and_courier_resolve_to_real_styles_of_liberation() {
    let lib = lib();
    for (family, twin, first) in [
        ("Arial", "Liberation Sans", 10),
        ("helvetica", "Liberation Sans", 10),
        ("Times New Roman", "Liberation Serif", 14),
        ("Times", "Liberation Serif", 14),
        ("Courier New", "Liberation Mono", 18),
        ("COURIER", "Liberation Mono", 18),
    ] {
        for (k, (bold, italic)) in [(false, false), (true, false), (false, true), (true, true)]
            .into_iter()
            .enumerate()
        {
            let r = lib.resolve(family, bold, italic).unwrap();
            assert_eq!(r.family, twin, "{family}");
            assert_eq!(
                r.face,
                FaceId(first + k as u32),
                "{family} bold={bold} italic={italic}"
            );
            assert!(
                !r.synthetic_bold && !r.synthetic_italic && r.wght.is_none(),
                "{family}: {r:?}"
            );
        }
    }
    let l = layout_paragraph(
        &lib,
        &Paragraph::plain("x", RunStyle::new("Arial", 10.0)),
        400.0,
    )
    .unwrap();
    assert_eq!(
        l.lines[0].spans[0].css_font(),
        "400 10px \"Liberation Sans\""
    );
}

#[cfg(feature = "bundled-fonts")]
#[test]
fn liberation_has_the_office_advance_widths() {
    // Advance widths in font units (2048 per em), equal to Arial's, Times New Roman's and
    // Courier New's (compared with the Office fonts' `hmtx`, TASK-772).
    let lib = lib();
    let adv = |id: u32, c: char| {
        let f = lib.face(FaceId(id), None).unwrap();
        f.glyph_hor_advance(f.glyph_index(c).unwrap()).unwrap()
    };
    for (c, sans, serif) in [
        (' ', 569, 512),
        ('0', 1139, 1024),
        ('a', 1139, 909),
        ('W', 1933, 1933),
        ('m', 1706, 1593),
    ] {
        assert_eq!(adv(10, c), sans, "Liberation Sans {c:?}");
        assert_eq!(adv(14, c), serif, "Liberation Serif {c:?}");
    }
    // Courier New and Liberation Mono: every character 0.6 em.
    for c in [' ', 'i', 'W', 'ệ'] {
        assert_eq!(adv(18, c), 1229, "Liberation Mono {c:?}");
    }
}

#[cfg(feature = "bundled-fonts")]
#[test]
fn liberation_covers_all_of_vietnamese() {
    let lib = lib();
    let letters: String = "aăâeêioôơuưy"
        .chars()
        .flat_map(|b| {
            ["", "\u{300}", "\u{301}", "\u{303}", "\u{309}", "\u{323}"]
                .map(move |m| format!("{b}{m}"))
        })
        .chain(["đ".to_string()])
        .collect();
    let all = format!("{letters}{}", letters.to_uppercase());
    for (family, twin) in [
        ("Arial", "Liberation Sans"),
        ("Times New Roman", "Liberation Serif"),
        ("Courier New", "Liberation Mono"),
    ] {
        for (bold, italic) in [(false, false), (true, false), (false, true), (true, true)] {
            let style = RunStyle {
                bold,
                italic,
                ..RunStyle::new(family, 11.0)
            };
            let l = layout_paragraph(&lib, &Paragraph::plain(&all, style), 1.0e6).unwrap();
            let fams: Vec<&str> = l.lines[0]
                .spans
                .iter()
                .map(|s| s.font.family.as_str())
                .collect();
            assert_eq!(fams, [twin], "{family} bold={bold} italic={italic}");
            assert!(l.lines[0]
                .spans
                .iter()
                .flat_map(|s| &s.glyphs)
                .all(|g| g.id != 0));
        }
    }
}

/// A host with system fonts only (no bundled faces): a missing alias target or fallback
/// family resolves to a common system family of the right class, never to a symbol face
/// that happens to load first.
#[test]
fn system_only_libraries_fall_back_to_common_text_families() {
    use super::synth_font::font;
    let latin = "AaBbCcHhIiOo0123456789 ";
    let mut lib = FontLibrary::new();
    lib.add_font_data(font("Apple Symbols", "AaBb", 0));
    lib.add_font_data(font("Arial", latin, 0));
    lib.add_font_data(font("Times New Roman", latin, 0));
    lib.add_font_data(font("Menlo", latin, 0));
    let family = |name: &str| lib.resolve(name, false, false).unwrap().family;
    assert_eq!(family("Calibri"), "Arial");
    assert_eq!(family("Some Unknown Face"), "Arial");
    assert_eq!(family("Cambria"), "Times New Roman");
    assert_eq!(family("Consolas"), "Menlo");
    assert_eq!(family("Apple Symbols"), "Apple Symbols", "asked by name");

    // No common family: the first face that is not a symbol face.
    let mut lib = FontLibrary::new();
    lib.add_font_data(font("LastResort", latin, 0));
    lib.add_font_data(font("Zapf Text", latin, 0));
    assert_eq!(
        lib.resolve("Calibri", false, false).unwrap().family,
        "Zapf Text"
    );

    // A metric twin asked by name stands in for the Office family it copies.
    let mut lib = FontLibrary::new();
    lib.add_font_data(font("Webdings", latin, 0));
    lib.add_font_data(font("Calibri", latin, 0));
    lib.add_font_data(font("Cambria", latin, 0));
    assert_eq!(
        lib.resolve("Carlito", false, false).unwrap().family,
        "Calibri"
    );
    assert_eq!(
        lib.resolve("Caladea", false, false).unwrap().family,
        "Cambria"
    );
}
