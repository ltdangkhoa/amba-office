use super::fib::{pair, Fib};
use super::piece::{cp1252, Clx};
use super::sprm::{self, Chp, Pap};
use super::stsh::{self, Stsh};
use super::test_writer::{run_of, sample, sample_doc, streams, Pieces};
use super::*;

fn part(docx: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(docx)).unwrap();
    let mut s = String::new();
    std::io::Read::read_to_string(&mut z.by_name(name).unwrap(), &mut s).unwrap();
    s
}

fn model_of(p: Pieces) -> model::Model {
    let (wd, table) = streams(&sample_doc(p));
    let fib = Fib::parse(&wd).unwrap();
    model::read(&fib, &wd, &table, &[]).unwrap()
}

#[test]
fn fib_reads_version_flags_and_pairs() {
    let (wd, _) = streams(&sample_doc(Pieces::Unicode));
    let fib = Fib::parse(&wd).unwrap();
    assert_eq!(fib.n_fib, 0x00C1);
    assert!(fib.table_1 && !fib.complex && !fib.encrypted);
    assert!(fib.ccp.text > 100);
    assert!(fib.pair(pair::CLX).1 > 0);
    assert_eq!(fib.pair(500), (0, 0));
    assert!(
        Fib::parse(&streams(&sample_doc(Pieces::Complex)).0)
            .unwrap()
            .complex
    );
}

#[test]
fn fib_refusals() {
    let (wd, table) = streams(&sample_doc(Pieces::Unicode));
    let mut bad = wd.clone();
    bad[0] = 0;
    assert_eq!(
        convert_streams(&bad, &table, None).unwrap_err(),
        DocError::NotDoc
    );
    let mut old = wd.clone();
    old[2..4].copy_from_slice(&0x0065u16.to_le_bytes());
    assert_eq!(
        convert_streams(&old, &table, None).unwrap_err().code(),
        "doc_too_old"
    );
    let mut enc = wd.clone();
    enc[11] |= 0x01;
    assert_eq!(
        convert_streams(&enc, &table, None).unwrap_err().code(),
        "doc_encrypted"
    );
    assert_eq!(
        convert(b"not a compound file").unwrap_err().code(),
        "doc_not_word97"
    );
}

#[test]
fn piece_table_plain_complex_and_8bit() {
    for (p, pieces, prcs) in [
        (Pieces::Unicode, 1, 0),
        (Pieces::EightBit, 1, 0),
        (Pieces::Complex, 2, 1),
    ] {
        let (wd, table) = streams(&sample_doc(p));
        let fib = Fib::parse(&wd).unwrap();
        let (fc, lcb) = fib.pair(pair::CLX);
        let clx = Clx::parse(&table, fc, lcb).unwrap();
        assert_eq!((clx.pieces.len(), clx.prcs.len()), (pieces, prcs), "{p:?}");
        assert_eq!(clx.pieces[0].compressed, p == Pieces::EightBit);
    }
    assert_eq!(cp1252(0x96), 0x2013);
    assert_eq!(cp1252(0xE9), 0xE9);
}

#[test]
fn piece_table_errors() {
    // A Pcdt whose piece points past the stream, and a missing Pcdt.
    let mut clx = vec![0x02];
    clx.extend_from_slice(&16u32.to_le_bytes());
    for v in [0u32, 10] {
        clx.extend_from_slice(&v.to_le_bytes());
    }
    clx.extend_from_slice(&[0, 0]);
    clx.extend_from_slice(&0x0FFF_0000u32.to_le_bytes());
    clx.extend_from_slice(&[0, 0]);
    let parsed = Clx::parse(&clx, 0, clx.len() as u32).unwrap();
    assert!(piece::read_text(&[0u8; 64], &parsed.pieces, 10, 10).is_err());
    assert!(Clx::parse(&[0x07, 0, 0], 0, 3).is_err());
}

#[test]
fn sprm_iteration_is_bounded() {
    let mut g = super::test_writer::s8(0x0835, 1);
    g.extend_from_slice(&[0x43, 0x4A, 0x18]); // sprmCHps with a truncated operand
    let ops: Vec<u16> = sprm::iter(&g).map(|s| s.op).collect();
    assert_eq!(ops, vec![0x0835]);
    // sprmPChgTabs with size 255: one deleted stop (pos + tolerance), one added.
    let mut t = vec![
        0x15, 0xC6, 255, 1, 0x10, 0x00, 0x05, 0x00, 1, 0xA0, 0x05, 0x01,
    ];
    t.extend_from_slice(&[0x05, 0x24, 1]); // sprmPFKeep follows
    let mut pap = Pap::default();
    pap.apply(&t);
    assert_eq!(pap.keep, Some(true));
    assert_eq!(
        pap.tabs.iter().map(|t| (t.pos, t.kind)).collect::<Vec<_>>(),
        vec![(16, 255), (1440, 1)]
    );
}

#[test]
fn toggles_resolve_against_the_style() {
    let base = Chp {
        bold: Some(true),
        ..Chp::default()
    };
    let mut c = Chp::default();
    c.apply(&[0x35, 0x08, 0x81, 0x36, 0x08, 0x81], &base);
    assert_eq!((c.bold, c.italic), (Some(false), Some(true)));
    let mut c = Chp::default();
    c.apply(&[0x35, 0x08, 0x80], &base);
    assert_eq!(c.bold, Some(true));
}

#[test]
fn styles_fonts_and_inheritance() {
    let (wd, table) = streams(&sample_doc(Pieces::Unicode));
    let fib = Fib::parse(&wd).unwrap();
    let (fc, lcb) = fib.pair(pair::STSHF);
    let st = Stsh::parse(&table, fc, lcb);
    assert_eq!(st.get(1).unwrap().name, "heading 1");
    assert_eq!(st.get(13).unwrap().kind, stsh::Kind::Char);
    assert!(st.get(3).is_none());
    assert_eq!(st.id(1), "Heading1");
    assert_eq!(st.id(14), "ListParagraph14");
    let h1 = st.chp(1);
    assert_eq!(
        (h1.bold, h1.size, h1.font_ascii),
        (Some(true), Some(32), Some(1))
    );
    // Heading 2 inherits the Normal font.
    assert_eq!(st.chp(2).font_ascii, Some(0));
    let (fc, lcb) = fib.pair(pair::STTBF_FFN);
    assert_eq!(
        stsh::fonts(&table, fc, lcb)
            .into_iter()
            .map(|(name, _)| name)
            .collect::<Vec<_>>(),
        vec!["Times New Roman", "Arial", "Symbol", "Courier New"]
    );
}

#[test]
fn lists_and_overrides() {
    let m = model_of(Pieces::Unicode);
    assert_eq!(m.lists.len(), 2);
    assert_eq!(m.lists[0].levels.len(), 9);
    assert_eq!(m.lists[0].levels[0].text, vec![0, '.' as u16]);
    assert_eq!(m.lists[0].levels[1].nfc, 4);
    assert_eq!(m.lists[1].levels[0].nfc, 23);
    assert_eq!(
        m.lfos.iter().map(|l| l.lsid).collect::<Vec<_>>(),
        vec![100, 200]
    );
}

#[test]
fn paragraphs_runs_fields_and_tables() {
    let m = model_of(Pieces::Unicode);
    assert_eq!(m.text(0), "Báo cáo quý");
    assert_eq!(m.paras[0].istd, 1);
    assert_eq!(m.text(1), "Doanh thu tăng mạnh trong quý. Màu đỏ");
    let bold = &m.paras[1].runs[1];
    assert_eq!(bold.chp.bold, Some(true));
    let red = &m.paras[1].runs[3];
    assert_eq!(
        (red.chp.color.as_deref(), red.chp.underline),
        (Some("FF0000"), Some(1))
    );
    assert_eq!(m.paras[2].pap.jc, Some(1));
    // Field code hidden, result shown.
    let field = m.paras.iter().position(|p| p.pap.tabs.len() == 1).unwrap();
    assert_eq!(m.text(field), "Trang\t1");
    // Cells and rows.
    let ends: Vec<model::End> = m.paras[4..16].iter().map(|p| p.end).collect();
    assert_eq!(ends.iter().filter(|e| **e == model::End::Row).count(), 3);
    assert_eq!(ends.iter().filter(|e| **e == model::End::Cell).count(), 9);
    let row = &m.paras[7].pap.tap;
    assert_eq!(row.centers, vec![0, 3000, 6000, 9000]);
    assert!(row.borders[0].is_some());
    assert!(m.paras[15].pap.tap.cells[0].first_merged && m.paras[15].pap.tap.cells[1].merged);
    assert_eq!(m.sections.len(), 2);
    assert!(m.sections[1].landscape && m.sections[1].columns == 2);
    assert_eq!(
        m.stories,
        vec![Story {
            kind: "main",
            cp: 0..m.paras.last().unwrap().cp.end
        }]
    );
}

#[test]
fn complex_pieces_apply_their_prm_and_8bit_text_decodes() {
    let m = model_of(Pieces::Complex);
    let unicode = model_of(Pieces::Unicode);
    assert_eq!(m.paras.len(), unicode.paras.len());
    for i in 0..m.paras.len() {
        assert_eq!(m.text(i), unicode.text(i));
    }
    // The second piece carries an italic Prm.
    let last = m.paras.last().unwrap();
    assert_eq!(last.runs[0].chp.italic, Some(true));
    assert_eq!(m.paras[0].runs[0].chp.italic, None);
    let eight = model_of(Pieces::EightBit);
    assert_eq!(
        eight.text(1),
        "Sales grew strongly this quarter \u{2013} café. In red"
    );
}

#[test]
fn docx_parts_carry_styles_tables_lists_and_sections() {
    let c = convert(&sample(Pieces::Unicode)).unwrap();
    assert_eq!(
        (c.report.n_fib, c.report.tables, c.report.paragraphs),
        (0x00C1, 1, 23)
    );
    assert!(c.report.left.is_empty());
    let doc = part(&c.docx, "word/document.xml");
    assert!(doc.contains("<w:pStyle w:val=\"Heading1\"/>"));
    assert!(doc.contains("<w:gridSpan w:val=\"2\"/>"));
    assert!(doc.contains("w:orient=\"landscape\""));
    assert!(doc.contains("<w:cols w:num=\"2\""));
    assert!(doc.contains("<w:rStyle w:val=\"Strong13\"/>"));
    assert!(doc.contains("<w:numId w:val=\"1\"/>"));
    assert!(doc.contains("<w:tab w:val=\"right\" w:leader=\"none\" w:pos=\"4320\"/>"));
    let num = part(&c.docx, "word/numbering.xml");
    assert!(
        num.contains("<w:lvlText w:val=\"%1.\"/>")
            && num.contains("<w:lvlText w:val=\"\u{2022}\"/>")
    );
    let styles = part(&c.docx, "word/styles.xml");
    assert!(styles.contains(
        "w:styleId=\"Heading1\"><w:name w:val=\"heading 1\"/><w:basedOn w:val=\"Normal\"/>"
    ));
    assert!(styles.contains("w:ascii=\"Arial\""));
}

#[test]
fn symbol_font_bullets_without_a_look_alike_stay_private_use() {
    use super::test_writer::write;
    let mut d = sample_doc(Pieces::Unicode);
    // A Wingdings diamond (0xF076) on the bulleted list's second level.
    let bullet = d.lists.iter_mut().find(|l| l.1[0].1 == [0xF0B7]).unwrap();
    bullet.1[1].1 = vec![0xF076];
    let num = part(&convert(&write(&d)).unwrap().docx, "word/numbering.xml");
    assert!(num.contains("<w:lvlText w:val=\"\u{F076}\"/>"), "{num}");
    assert!(!num.contains("<w:lvlText w:val=\"v\"/>"));
    assert!(num.contains("<w:lvlText w:val=\"\u{2022}\"/>"));
}

#[test]
fn auto_and_contextual_paragraph_spacing_reach_the_twin() {
    use super::test_writer::{s8, write};
    let mut d = sample_doc(Pieces::Unicode);
    d.paras[0]
        .papx
        .extend([s8(0x245B, 1), s8(0x245C, 1), s8(0x246D, 1)].concat());
    let doc = part(&convert(&write(&d)).unwrap().docx, "word/document.xml");
    let p0 = &doc[doc.find("<w:p>").unwrap()..doc.find("</w:p>").unwrap()];
    assert!(
        p0.contains("w:beforeAutospacing=\"1\"") && p0.contains("w:afterAutospacing=\"1\""),
        "{p0}"
    );
    let (ind, ctx) = (
        p0.find("<w:spacing").unwrap(),
        p0.find("<w:contextualSpacing/>"),
    );
    assert!(
        ctx.is_some_and(|c| c > ind),
        "after w:spacing, as the schema orders it: {p0}"
    );
}

#[test]
fn an_empty_paragraph_keeps_its_mark_size() {
    use super::test_writer::{para, run, s16, write};
    let mut d = sample_doc(Pieces::Unicode);
    // U+E4FF gives the paragraph mark the run's CHPX: sprmCHps 8 pt.
    d.paras.insert(
        1,
        para(0, vec![], vec![run("\u{E4FF}", s16(0x4A43, 16))], 0x0D),
    );
    let doc = part(&convert(&write(&d)).unwrap().docx, "word/document.xml");
    assert!(
        doc.contains("<w:p><w:pPr><w:rPr><w:sz w:val=\"16\"/>"),
        "{}",
        &doc[..2000.min(doc.len())]
    );
}

#[test]
fn rows_keep_cant_split_and_header_flags() {
    use super::test_writer::{s8, write};
    let mut d = sample_doc(Pieces::Unicode);
    let row_end = d
        .paras
        .iter_mut()
        .find(|p| p.papx.windows(3).any(|w| w == [0x17, 0x24, 1]))
        .expect("a row end");
    row_end.papx.extend([s8(0x3403, 1), s8(0x3404, 1)].concat());
    let doc = part(&convert(&write(&d)).unwrap().docx, "word/document.xml");
    let tr = &doc[doc.find("<w:tr>").unwrap()..];
    assert!(
        tr.starts_with("<w:tr><w:trPr><w:cantSplit/>"),
        "{}",
        &tr[..200]
    );
    assert!(tr[..tr.find("</w:trPr>").unwrap()].ends_with("<w:tblHeader/>"));
    assert_eq!(doc.matches("<w:cantSplit/>").count(), 1);
}

#[test]
fn cell_edges_a_twip_apart_share_one_grid_column() {
    use super::test_writer::{cat, def_table, s8, sprm, table_borders, write};
    let mut d = sample_doc(Pieces::Unicode);
    // The last row ends 1 twip later than the others.
    let row_end = d.paras.iter_mut().rev().find(|p| p.end == 0x07).unwrap();
    row_end.papx = cat(&[
        s8(0x2416, 1),
        s8(0x2417, 1),
        sprm(0x6649, &1i32.to_le_bytes()),
        def_table(&[0, 3000, 6000, 9001], &[0, 0, 0]),
        table_borders(),
    ]);
    let doc = part(&convert(&write(&d)).unwrap().docx, "word/document.xml");
    let grid = &doc[doc.find("<w:tblGrid>").unwrap()..doc.find("</w:tblGrid>").unwrap()];
    assert_eq!(grid.matches("<w:gridCol").count(), 3, "{grid}");
    assert!(doc.contains("<w:tcW w:w=\"3001\" w:type=\"dxa\"/>"));
    assert!(!doc.contains("<w:gridCol w:w=\"1\"/>"));
}

#[test]
fn huge_paragraph_properties_come_from_the_data_stream() {
    use super::test_writer::{sprm, write};
    let plain = sample_doc(Pieces::Unicode);
    let mut d = sample_doc(Pieces::Unicode);
    // Every row end keeps its table properties in the Data stream (sprmPHugePapx).
    for p in d
        .paras
        .iter_mut()
        .filter(|p| p.end == 0x07 && p.papx.len() > 40)
    {
        let at = d.extra.art.data.len() as u32;
        d.extra.art.data.extend((p.papx.len() as u16).to_le_bytes());
        d.extra.art.data.extend(&p.papx);
        p.papx = sprm(0x6646, &at.to_le_bytes());
    }
    assert!(!d.extra.art.data.is_empty());
    let doc = |d| part(&convert(&write(d)).unwrap().docx, "word/document.xml");
    let (huge, want) = (doc(&d), doc(&plain));
    assert!(huge.contains("<w:gridCol w:w=\"3000\"/>"));
    assert_eq!(huge, want);
}

/// The paragraphs of a run share its huge block; reading it again for each took 20 seconds.
#[test]
fn many_paragraphs_with_one_huge_block_open_in_time() {
    use super::test_writer::{para, run_of, s8, sprm, write};
    const MANY: usize = 300_000;
    let mut d = sample_doc(Pieces::Unicode);
    let block = s8(0x2403, 1).repeat(21_000);
    let at = d.extra.art.data.len() as u32;
    d.extra.art.data.extend((block.len() as u16).to_le_bytes());
    d.extra.art.data.extend(&block);
    let text = "\r".repeat(MANY);
    d.paras.insert(
        1,
        para(
            0,
            sprm(0x6646, &at.to_le_bytes()),
            vec![run_of(&text)],
            0x0D,
        ),
    );
    let bytes = write(&d);
    let start = std::time::Instant::now();
    let doc = part(&convert(&bytes).unwrap().docx, "word/document.xml");
    let took = start.elapsed();
    assert!(doc.matches("<w:jc w:val=\"center\"/>").count() > MANY);
    assert!(took.as_secs() < 10, "{took:?}");
}

#[test]
fn docx_lays_out_as_two_pages_and_reads_as_blocks() {
    let c = convert(&sample(Pieces::Unicode)).unwrap();
    let fonts = crate::text::FontLibrary::bundled();
    let laid = crate::docx_layout::layout_docx(&c.docx, &fonts, &Default::default()).unwrap();
    assert_eq!(laid.pages.len(), 2);
    assert!(laid.pages[1].list.width > laid.pages[1].list.height);
    let blocks = crate::docx::step_diff::body_blocks(&c.docx).unwrap();
    assert!(blocks.iter().any(|b| b.text.contains("Tóm tắt")));
}

#[test]
fn field_nesting_is_limited() {
    let mut doc = sample_doc(Pieces::Unicode);
    doc.paras[0].runs.push(run_of(&"\u{13}".repeat(65)));
    let (wd, table) = streams(&doc);
    assert_eq!(
        convert_streams(&wd, &table, None).unwrap_err().code(),
        "doc_limit"
    );
}

#[test]
fn piece_count_is_limited() {
    let n = piece::MAX_PIECES + 1;
    let mut clx = vec![0x02];
    clx.extend_from_slice(&((4 + 12 * n) as u32).to_le_bytes());
    clx.resize(clx.len() + 4 + 12 * n, 0);
    assert!(matches!(
        Clx::parse(&clx, 0, clx.len() as u32),
        Err(DocError::Limit(_))
    ));
}

/// About 10,000 mutated seeds: random bytes, extreme values and truncations in both
/// streams. None may panic.
#[test]
fn hostile_inputs_never_panic() {
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let (mut ok, mut err) = (0, 0);
    for p in [Pieces::Unicode, Pieces::EightBit, Pieces::Complex] {
        let (wd, table) = streams(&sample_doc(p));
        for _ in 0..3400 {
            let (mut a, mut b) = (wd.clone(), table.clone());
            let target = if next() % 2 == 0 { &mut a } else { &mut b };
            for _ in 0..1 + next() % 4 {
                let at = (next() as usize) % target.len();
                match next() % 4 {
                    0 => target[at] = next() as u8,
                    1 => {
                        let v =
                            [0u32, 0xFFFF_FFFF, 0x7FFF_FFFF, 0x0000_FFFF][(next() % 4) as usize];
                        let end = (at + 4).min(target.len());
                        target[at..end].copy_from_slice(&v.to_le_bytes()[..end - at]);
                    }
                    2 => target.truncate(at.max(1)),
                    _ => {
                        let v = (next() % 64) as u8;
                        target[at] = target[at].wrapping_add(v);
                    }
                }
            }
            match convert_streams(&a, &b, None) {
                Ok(_) => ok += 1,
                Err(_) => err += 1,
            }
        }
    }
    assert_eq!(ok + err, 10_200);
    assert!(ok > 0 && err > 0);
}

/// Writes the synthetic files and our conversions for the x2t cross-check
/// (`DOC_SAMPLE_DIR=... cargo test -p amba-office doc::tests::write_samples -- --ignored`).
#[test]
#[ignore]
fn write_samples() {
    let dir = std::path::PathBuf::from(std::env::var("DOC_SAMPLE_DIR").expect("DOC_SAMPLE_DIR"));
    for (name, p) in [
        ("unicode", Pieces::Unicode),
        ("eightbit", Pieces::EightBit),
        ("complex", Pieces::Complex),
    ] {
        let bytes = sample(p);
        std::fs::write(dir.join(format!("{name}.doc")), &bytes).unwrap();
        std::fs::write(
            dir.join(format!("{name}.ours.docx")),
            convert(&bytes).unwrap().docx,
        )
        .unwrap();
    }
    let bytes = super::test_writer::write(&super::test_writer::stories_doc());
    std::fs::write(dir.join("stories.doc"), &bytes).unwrap();
    std::fs::write(dir.join("stories.ours.docx"), convert(&bytes).unwrap().docx).unwrap();
    use super::test_frames::{headers_doc, legacy_doc, numbering_doc, positioned_doc, Legacy};
    for (name, doc) in [
        ("positioned", positioned_doc()),
        ("headers", headers_doc()),
        ("numbering", numbering_doc()),
        ("tcvn3", legacy_doc(Legacy::Tcvn3)),
        ("vni", legacy_doc(Legacy::Vni)),
    ] {
        std::fs::write(
            dir.join(format!("{name}.doc")),
            super::test_writer::write(&doc),
        )
        .unwrap();
    }
}

#[test]
fn font_table_keeps_family_pitch_panose_and_alt_name() {
    // One FFN: modern family, fixed pitch, panose, "Foo Mono\0Bar\0".
    let mut ffn = vec![0u8; 40];
    ffn[1] = 0x31;
    ffn[5] = 9;
    ffn[6..16].copy_from_slice(&[2, 11, 6, 9, 0, 0, 0, 0, 0, 0]);
    for c in "Foo Mono\0Bar\0".encode_utf16() {
        ffn.extend_from_slice(&c.to_le_bytes());
    }
    ffn[0] = (ffn.len() - 1) as u8;
    let mut table = vec![1, 0, 0, 0];
    table.extend_from_slice(&ffn);
    let fonts = stsh::fonts(&table, 0, table.len() as u32);
    let (name, kind) = &fonts[0];
    assert_eq!(name, "Foo Mono");
    assert_eq!((kind.family, kind.pitch), (3, 1));
    assert_eq!(kind.alt.as_deref(), Some("Bar"));
    assert_eq!(kind.panose[1], 11);

    let c = convert(&sample(Pieces::Unicode)).unwrap();
    let table = part(&c.docx, "word/fontTable.xml");
    assert!(table.contains(
        "<w:font w:name=\"Arial\"><w:family w:val=\"roman\"/><w:pitch w:val=\"variable\"/></w:font>"
    ));
    assert!(part(&c.docx, "[Content_Types].xml").contains("/word/fontTable.xml"));
}

#[cfg(feature = "bundled-fonts")]
#[test]
fn an_unknown_roman_font_lays_out_in_the_serif_twin() {
    let doc = super::test_writer::unknown_font_doc();
    let c = convert(&super::test_writer::write(&doc)).unwrap();
    let fonts = crate::text::FontLibrary::bundled();
    let laid = crate::docx_layout::layout_docx(&c.docx, &fonts, &Default::default()).unwrap();
    let list = &laid.pages[0].list;
    let families: Vec<&str> = list.fonts.iter().map(|f| f.family.as_str()).collect();
    assert!(families.contains(&"Liberation Serif"), "{families:?}");
    assert!(!families.contains(&"Noto Sans"), "{families:?}");
}

#[test]
fn a_toc_entry_wraps_its_heading_and_keeps_the_page_number_at_the_margin() {
    use crate::display::Item;
    let c = convert(&super::test_writer::write(&super::test_writer::toc_doc())).unwrap();
    let fonts = crate::text::FontLibrary::bundled();
    let laid = crate::docx_layout::layout_docx(&c.docx, &fonts, &Default::default()).unwrap();
    let runs: Vec<_> = laid.pages[0]
        .list
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Glyphs(g) => Some(g),
            _ => None,
        })
        .collect();
    let num = runs.iter().find(|r| r.text == "13").expect("page number");
    let same_line = |y: f32| runs.iter().filter(move |r| (r.y - y).abs() < 0.5);
    let dots = same_line(num.y).find(|r| r.text.starts_with("....."));
    assert!(dots.is_some(), "dots before the page number");
    let words: String = same_line(num.y).map(|r| r.text.as_str()).collect();
    assert!(
        words.contains("neighbours"),
        "the heading's last word: {words}"
    );
    // The entry takes two lines: the first starts with the number, the heading wraps once.
    let first = runs.iter().find(|r| r.text.starts_with("6.1.4")).unwrap();
    let second: Vec<f32> = runs
        .iter()
        .filter(|r| r.y > first.y + 0.5 && r.y < num.y - 0.5)
        .map(|r| r.y)
        .collect();
    assert!(second.is_empty(), "no line between: {second:?}");
    // 1134 twips margin plus the 9638 twip stop.
    let stop = (1134.0 + 9638.0) / 20.0;
    assert!(num.x < stop && num.x > stop - 20.0, "number at {}", num.x);
}

#[test]
fn positioned_tables_and_frames_reach_the_twin() {
    let doc = super::test_frames::positioned_doc();
    let c = convert(&super::test_writer::write(&doc)).unwrap();
    let xml = part(&c.docx, "word/document.xml");
    assert!(
        xml.contains("w:vertAnchor=\"text\" w:horzAnchor=\"text\" w:tblpX=\"0\" w:tblpY=\"2835\""),
        "{xml}"
    );
    let frame = "<w:framePr w:w=\"2880\" w:wrap=\"around\" w:vAnchor=\"page\" \
                 w:hAnchor=\"page\" w:xAlign=\"right\" w:y=\"5760\"/>";
    assert!(xml.contains(frame), "{xml}");
    assert_eq!(xml.matches("<w:framePr").count(), 1);
}

#[test]
fn cjk_and_ordinal_list_numbers_reach_the_twin_and_the_page() {
    let doc = super::test_frames::numbering_doc();
    let c = convert(&super::test_writer::write(&doc)).unwrap();
    let num = part(&c.docx, "word/numbering.xml");
    assert!(
        num.contains("<w:numFmt w:val=\"chineseCounting\"/>"),
        "{num}"
    );
    assert!(num.contains("<w:numFmt w:val=\"ordinal\"/>"), "{num}");
    let fonts = crate::text::FontLibrary::bundled();
    let laid = crate::docx_layout::layout_docx(&c.docx, &fonts, &Default::default()).unwrap();
    let text: String = laid.pages[0]
        .list
        .items
        .iter()
        .filter_map(|i| match i {
            crate::display::Item::Glyphs(g) => Some(g.text.as_str()),
            _ => None,
        })
        .collect();
    assert!(text.contains("一、") && text.contains("二、"), "{text}");
    assert!(text.contains("1st"), "{text}");
}

#[test]
fn legacy_vietnamese_text_keeps_its_font_and_bytes() {
    use super::test_frames::{legacy_doc, Legacy};
    for enc in [Legacy::Tcvn3, Legacy::Vni] {
        let c = convert(&super::test_writer::write(&legacy_doc(enc))).unwrap();
        let xml = part(&c.docx, "word/document.xml");
        assert!(
            xml.contains(&format!("w:ascii=\"{}\"", enc.font())),
            "{xml}"
        );
        assert!(xml.contains(enc.text()), "{enc:?}: {xml}");
    }
}

/// The texts of notes, comments and headers follow each other, so none is read twice.
#[test]
fn texts_of_notes_do_not_share_characters() {
    let table: Vec<u8> = [0u32, 100, 0, 100, 0, 100, 120]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let plc = super::plc::Plc::read(&table, 0, table.len() as u32, 0, "a PLC").unwrap();
    let texts = super::subdoc::texts(&plc, &(1000..2000));
    let want = [
        1000..1100,
        1100..1100,
        1100..1100,
        1100..1100,
        1100..1100,
        1100..1120,
    ];
    assert_eq!(texts, want);
}
