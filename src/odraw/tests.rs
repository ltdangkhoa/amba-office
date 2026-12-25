use std::io::Write;

use super::records::{parse, parse_one, types};
use super::shape::{flags, pid};
use super::*;

fn rec(ver: u16, instance: u16, t: u16, body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(body.len() + 8);
    v.extend(((instance << 4) | ver).to_le_bytes());
    v.extend(t.to_le_bytes());
    v.extend((body.len() as u32).to_le_bytes());
    v.extend(body);
    v
}

fn container(t: u16, kids: &[Vec<u8>]) -> Vec<u8> {
    rec(0xF, 0, t, &kids.concat())
}

fn fopt(props: &[(u16, u32)], complex: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    for (id, v) in props {
        b.extend(id.to_le_bytes());
        b.extend(v.to_le_bytes());
    }
    b.extend(complex);
    rec(3, props.len() as u16, types::FOPT, &b)
}

fn sp(spt: u16, spid: u32, fl: u32, extra: &[Vec<u8>]) -> Vec<u8> {
    let mut fsp = spid.to_le_bytes().to_vec();
    fsp.extend(fl.to_le_bytes());
    let mut kids = vec![rec(2, spt, types::FSP, &fsp)];
    kids.extend_from_slice(extra);
    container(types::SP_CONTAINER, &kids)
}

#[test]
fn parses_nested_containers_with_offsets_and_raw_bytes() {
    let inner = sp(1, 1025, 0, &[]);
    let bytes = container(types::SPGR_CONTAINER, &[inner.clone(), inner.clone()]);
    let tree = parse(&bytes, 100, &Limits::default()).unwrap();
    assert_eq!(tree.len(), 1);
    let g = &tree[0];
    assert!(g.is_container());
    assert_eq!(g.offset, 100);
    assert_eq!(g.children.len(), 2);
    assert_eq!(g.children[1].offset, 108 + inner.len());
    assert_eq!(g.children[1].raw, &inner[..]);
    assert_eq!(g.find(types::FSP).unwrap().instance, 1);
    assert_eq!(
        parse_one(&bytes, 0, &Limits::default()).unwrap().raw.len(),
        bytes.len()
    );
}

#[test]
fn overrun_depth_and_count_are_errors_not_panics() {
    let mut bad = container(types::SP_CONTAINER, &[rec(0, 0, types::FSP, &[0; 8])]);
    bad[4] = 200;
    assert!(matches!(
        parse(&bad, 0, &Limits::default()),
        Err(OdrawError::Corrupt(_))
    ));
    let mut deep = rec(0, 0, types::FSP, &[]);
    for _ in 0..40 {
        deep = container(types::SPGR_CONTAINER, &[deep]);
    }
    assert!(matches!(
        parse(&deep, 0, &Limits::default()),
        Err(OdrawError::Limit(_))
    ));
    let many: Vec<u8> = (0..20).flat_map(|_| rec(0, 0, 1, &[])).collect();
    let small = Limits {
        max_records: 10,
        ..Limits::default()
    };
    assert!(matches!(parse(&many, 0, &small), Err(OdrawError::Limit(_))));
    // Trailing bytes shorter than a header are ignored.
    let mut tail = rec(0, 0, 1, &[]);
    tail.extend([1, 2, 3]);
    assert_eq!(parse(&tail, 0, &Limits::default()).unwrap().len(), 1);
}

#[test]
fn property_tables_read_simple_complex_bool_and_colour_values() {
    let name: Vec<u8> = "Hộp\0"
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    let t = fopt(
        &[
            (pid::FILL_COLOR, 0x0000_33CC),
            (pid::FILL_BOOLS, 0x0010_0010),
            (pid::LINE_BOOLS, 0x0008_0000),
            (pid::LINE_COLOR, 0x0800_0002),
            (0x8000 | pid::NAME, name.len() as u32),
            (0x4000 | pid::PIB, 3),
        ],
        &name,
    );
    let tree = parse(&t, 0, &Limits::default()).unwrap();
    let p = Props::read(&tree[0]);
    assert_eq!(p.color(pid::FILL_COLOR), Some(Color::Rgb(0xCC, 0x33, 0)));
    assert_eq!(p.flag(pid::FILL_BOOLS, 4), Some(true));
    assert_eq!(p.flag(pid::LINE_BOOLS, 3), Some(false));
    assert_eq!(p.flag(pid::SHADOW_BOOLS, 1), None);
    assert_eq!(p.color(pid::LINE_COLOR), Some(Color::Scheme(2)));
    assert_eq!(p.string(pid::NAME).as_deref(), Some("Hộp"));
    assert_eq!(p.get(pid::PIB), Some(3));
    assert!(p.0.iter().any(|x| x.id == pid::PIB && x.bid));
}

#[test]
fn drawing_reads_patriarch_groups_anchors_and_background() {
    let anchor = rec(0, 0, types::CLIENT_ANCHOR, &[1, 0, 2, 0, 3, 0, 4, 0]);
    let fspgr = rec(1, 0, types::FSPGR, &[0; 16]);
    let patriarch = sp(
        0,
        1024,
        flags::GROUP | flags::PATRIARCH,
        std::slice::from_ref(&fspgr),
    );
    let mut gr = vec![0u8; 0];
    for v in [10i32, 20, 110, 220] {
        gr.extend(v.to_le_bytes());
    }
    let group_head = sp(
        0,
        1026,
        flags::GROUP,
        &[rec(1, 0, types::FSPGR, &gr), anchor.clone()],
    );
    let child = sp(
        3,
        1027,
        flags::CHILD,
        &[rec(0, 0, types::CHILD_ANCHOR, &gr)],
    );
    let group = container(types::SPGR_CONTAINER, &[group_head, child]);
    let rect = sp(
        1,
        1025,
        flags::FLIP_H,
        &[fopt(&[(pid::ROTATION, 90 << 16)], &[]), anchor],
    );
    let deleted = sp(1, 1029, flags::DELETED, &[]);
    let spgr = container(types::SPGR_CONTAINER, &[patriarch, rect, group, deleted]);
    let bg = sp(1, 1028, flags::BACKGROUND, &[]);
    let dg = container(
        types::DG_CONTAINER,
        &[rec(0, 7, types::FDG, &[0; 8]), spgr, bg],
    );
    let tree = parse(&dg, 0, &Limits::default()).unwrap();
    let d = Drawing::read(&tree[0]);
    assert_eq!(d.id, 7);
    assert_eq!(d.background.as_ref().unwrap().spid, 1028);
    let shapes: Vec<_> = d.shapes().collect();
    assert_eq!(shapes.len(), 2);
    assert_eq!(shapes[0].shape_type, 1);
    assert_eq!(
        shapes[0].client_anchor,
        Some(&[1u8, 0, 2, 0, 3, 0, 4, 0][..])
    );
    assert!(shapes[1].is_group());
    assert_eq!(shapes[1].group_rect, Some([10, 20, 110, 220]));
    assert_eq!(shapes[1].children[0].child_anchor, Some([10, 20, 110, 220]));
    // DrawingML: rotated by 90°, so the stored bounds swap around the centre.
    let r = to_dml::unrotated([0, 0, 200, 100], &shapes[0].props);
    assert_eq!(r, [50, -50, 100, 200]);
    let x = to_dml::xfrm(shapes[0], r);
    assert!(
        x.contains("rot=\"5400000\"") && x.contains("flipH=\"1\""),
        "{x}"
    );
}

#[test]
fn fills_lines_shadows_and_insets_map_to_drawingml() {
    let t = fopt(
        &[
            (pid::FILL_COLOR, 0x0800_0004),
            (pid::FILL_OPACITY, 32768),
            (pid::LINE_WIDTH, 25400),
            (pid::LINE_DASHING, 6),
            (pid::LINE_END_ARROW, 1),
            (pid::SHADOW_BOOLS, 0x0002_0002),
            (pid::DX_TEXT_LEFT, 0),
            (pid::ANCHOR_TEXT, 1),
        ],
        &[],
    );
    let bytes = sp(3, 1, 0, &[t]);
    let tree = parse(&bytes, 0, &Limits::default()).unwrap();
    let s = Shape::read(&tree[0]).unwrap();
    let scheme = |c: Color| match c {
        Color::Scheme(4) => Some([0x11, 0x22, 0x33]),
        _ => None,
    };
    let x = to_dml::sp_pr(&s, [0, 0, 10, 10], &scheme, false);
    assert!(x.contains("prst=\"ellipse\""), "{x}");
    assert!(
        x.contains("<a:srgbClr val=\"112233\"><a:alpha val=\"50000\"/>"),
        "{x}"
    );
    assert!(
        x.contains("<a:ln w=\"25400\">")
            && x.contains("val=\"dash\"")
            && x.contains("tailEnd type=\"triangle\""),
        "{x}"
    );
    assert!(x.contains("outerShdw"), "{x}");
    let b = to_dml::body_pr(&s.props);
    assert!(
        b.contains("lIns=\"0\"") && b.contains("anchor=\"ctr\""),
        "{b}"
    );
    // Unfilled and line shapes.
    let none = sp(20, 2, 0, &[]);
    let tree = parse(&none, 0, &Limits::default()).unwrap();
    let s = Shape::read(&tree[0]).unwrap();
    assert_eq!(to_dml::fill(&s, &scheme), "<a:noFill/>");
    assert_eq!(to_dml::preset(20), "line");
    assert_eq!(to_dml::preset(4321), "rect");
}

fn blip_png(png: &[u8]) -> Vec<u8> {
    let mut b = vec![0xAB; 16];
    b.push(0xFF);
    b.extend(png);
    rec(0, 0x6E0, 0xF01E, &b)
}

fn fbse(bt: u8, size: u32, delay: u32, embedded: &[u8]) -> Vec<u8> {
    let mut b = vec![bt, bt];
    b.extend([0u8; 16]);
    b.extend(0xFFu16.to_le_bytes());
    b.extend(size.to_le_bytes());
    b.extend(1u32.to_le_bytes());
    b.extend(delay.to_le_bytes());
    b.extend([0, 0, 0, 0]);
    b.extend(embedded);
    rec(2, bt as u16, types::FBSE, &b)
}

#[test]
fn blip_store_reads_delayed_embedded_and_compressed_pictures() {
    let png = b"\x89PNG\r\n\x1a\nfake".to_vec();
    let mut delay = vec![0u8; 5];
    let at = delay.len() as u32;
    delay.extend(blip_png(&png));
    // An EMF, deflated, embedded in its store entry.
    let emf = b" EMF metafile bytes repeated repeated repeated".to_vec();
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(&emf).unwrap();
    let packed = z.finish().unwrap();
    let mut mb = vec![0u8; 16];
    mb.extend((emf.len() as u32).to_le_bytes());
    mb.extend([0u8; 24]);
    mb.extend((packed.len() as u32).to_le_bytes());
    mb.extend([0, 0xFE]);
    mb.extend(&packed);
    let emf_rec = rec(0, 0x3D4, 0xF01A, &mb);
    let store = container(
        types::BSTORE_CONTAINER,
        &[
            fbse(6, 40, at, &[]),
            fbse(2, emf_rec.len() as u32, 0, &emf_rec),
            fbse(0, 0, 0, &[]),
        ],
    );
    let dgg = container(types::DGG_CONTAINER, &[store]);
    let tree = parse(&dgg, 0, &Limits::default()).unwrap();
    let s = BlipStore::read(&tree[0]);
    assert_eq!(s.entries.len(), 3);
    let p = s.picture(1, Some(&delay), &Limits::default()).unwrap();
    assert_eq!((p.kind, p.data), (BlipKind::Png, png));
    let m = s.picture(2, None, &Limits::default()).unwrap();
    assert_eq!((m.kind, m.data), (BlipKind::Emf, emf));
    assert!(s.picture(3, Some(&delay), &Limits::default()).is_none());
    assert!(s.picture(0, Some(&delay), &Limits::default()).is_none());
    assert!(s.picture(1, None, &Limits::default()).is_none());
    let tiny = Limits {
        max_inflated: 4,
        ..Limits::default()
    };
    assert!(s.picture(2, None, &tiny).is_none());
}

#[test]
fn a_store_of_loose_records_takes_fbse_entries_and_bare_blips() {
    // `.doc` inline pictures list their BLIPs after the shape, not in a container.
    let png = b"\x89PNG\r\n\x1a\nfake".to_vec();
    let bare = blip_png(&png);
    let wrapped = fbse(6, bare.len() as u32, 0, &bare);
    let other = rec(0, 0, 0xF00A, &[0; 8]);
    let bytes = [bare.clone(), wrapped, other].concat();
    let recs = parse(&bytes, 0, &Limits::default()).unwrap();
    let s = BlipStore::from_records(&recs);
    assert_eq!(s.entries.len(), 2, "the FSP record is not a picture");
    for pib in [1, 2] {
        let p = s.picture(pib, None, &Limits::default()).unwrap();
        assert_eq!((p.kind, p.data), (BlipKind::Png, png.clone()));
    }
}

#[test]
fn a_dib_gets_a_bmp_file_header() {
    let mut dib = 40u32.to_le_bytes().to_vec();
    dib.extend([0u8; 10]);
    dib.extend(24u16.to_le_bytes());
    dib.extend([0u8; 24]);
    dib.extend([1, 2, 3, 0]);
    let mut b = vec![0u8; 17];
    b.extend(&dib);
    let bytes = rec(0, 0x7A8, 0xF01F, &b);
    let tree = parse(&bytes, 0, &Limits::default()).unwrap();
    let p = blip::read_blip(&tree[0], &Limits::default()).unwrap();
    assert_eq!(&p.data[..2], b"BM");
    assert_eq!(u32::from_le_bytes(p.data[10..14].try_into().unwrap()), 54);
}

#[test]
fn ten_thousand_mutated_drawings_never_panic() {
    let t = fopt(
        &[(pid::FILL_COLOR, 0xFF), (0x8000 | pid::NAME, 4)],
        &[65, 0, 0, 0],
    );
    let a = rec(0, 0, types::CLIENT_ANCHOR, &[0; 8]);
    let seed = container(
        types::DG_CONTAINER,
        &[container(
            types::SPGR_CONTAINER,
            &[sp(0, 1, 5, &[]), sp(1, 2, 0, &[t, a])],
        )],
    );
    let mut state = 0x2545_F491u32;
    for i in 0..10_000 {
        let mut m = seed.clone();
        for _ in 0..1 + i % 4 {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let at = state as usize % m.len();
            m[at] = (state >> 8) as u8;
        }
        if let Ok(tree) = parse(&m, 0, &Limits::default()) {
            for r in &tree {
                let d = Drawing::read(r);
                for s in d.shapes() {
                    let _ = to_dml::sp_pr(s, [0, 0, 1, 1], &|_| None, false);
                    let _ = to_dml::cust_geom(&s.props);
                    let _ = s.props.string(pid::NAME);
                }
                let _ = BlipStore::read(r).picture(1, Some(&m), &Limits::default());
            }
        }
    }
}

#[test]
fn freeforms_map_to_cust_geom_and_a_short_vertex_array_never_panics() {
    // Four 4-byte vertices declared, three present: the three are kept.
    let mut vertices: Vec<u8> = [4u16, 4, 0xFFF0]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    vertices.extend(
        [0i16, 0, 10, 0, 10, 10]
            .iter()
            .flat_map(|v| v.to_le_bytes()),
    );
    // moveTo, lineTo ×2, close.
    let segments: Vec<u8> = [3u16, 3, 2, 0x4000, 0x0002, 0x6001]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let t = fopt(
        &[
            (pid::GEO_RIGHT, 10),
            (pid::GEO_BOTTOM, 10),
            (0x8000 | pid::VERTICES, vertices.len() as u32),
            (0x8000 | pid::SEGMENT_INFO, segments.len() as u32),
        ],
        &[vertices, segments].concat(),
    );
    let tree = parse(&t, 0, &Limits::default()).unwrap();
    let g = to_dml::cust_geom(&Props::read(&tree[0])).unwrap();
    assert!(
        g.contains("<a:path w=\"10\" h=\"10\"><a:moveTo><a:pt x=\"0\" y=\"0\"/></a:moveTo><a:lnTo><a:pt x=\"10\" y=\"0\"/></a:lnTo><a:lnTo><a:pt x=\"10\" y=\"10\"/></a:lnTo><a:close/></a:path>"),
        "{g}"
    );
}

/// The pictures of a file have a bound together, and one over it is a box that says so.
#[test]
fn the_pictures_of_a_file_are_bounded_together() {
    use crate::doc::test_draw::Img;
    let mut emf = crate::metafile::writer::chart_emf();
    emf.resize(1_500_000, 0);
    let png = crate::ppt::test_writer::png();
    let store = [
        Img::Emf.fbse(&emf, true, 0),
        Img::Emf.fbse(&emf, true, 0),
        Img::Emf.fbse(&emf, true, 0),
        Img::Png.fbse(&png, true, 0),
    ]
    .concat();
    let recs = records::parse(&store, 0, &Limits::default()).unwrap();
    let store = BlipStore::from_records(&recs);
    let mut d = Decoder::default();
    assert_eq!(d.picture(&store, 1, None).unwrap().data, emf);
    assert_eq!(d.picture(&store, 2, None).unwrap().data, emf);
    let too_large = "the pictures of this file are too large";
    assert_eq!(
        d.picture(&store, 3, None),
        Err(Lost::Stand("emf", too_large.into()))
    );
    // What still fits is shown.
    assert_eq!(d.picture(&store, 4, None).unwrap().data, png);
    assert_eq!(d.picture(&store, 5, None), Err(Lost::Missing));
    // A file that stores more may show more.
    let mut d = Decoder::new(3_000_000);
    for pib in 1..=4 {
        assert!(d.picture(&store, pib, None).is_ok());
    }
}
