//! Synthetic `.xls` books with embedded charts and office-art shapes (X2P-F4c), built on
//! [`super::test_writer`].

use super::test_writer::*;
use crate::odraw::records::types as od;
use crate::ppt::test_writer::{cont, rec as orec};

/// The drawing group of the globals: an empty `OfficeArtDggContainer`.
fn drawing_group() -> Vec<u8> {
    rec(
        0x00EB,
        &cont(od::DGG_CONTAINER, 0, &[orec(0, 0, 0xF006, &[0; 16])]),
    )
}

/// A client anchor: flags, then column, offset, row, offset of the top-left and bottom-right.
pub fn anchor(a: [u16; 8]) -> Vec<u8> {
    let mut out = 0u16.to_le_bytes().to_vec();
    for v in a {
        out.extend(v.to_le_bytes());
    }
    out
}

/// An `OfficeArtSpContainer` of shape type `spt` with properties `fopt` (count, bytes).
pub fn sp(spt: u16, spid: u32, flags: u32, fopt: (u16, &[u8]), tail: &[Vec<u8>]) -> Vec<u8> {
    let mut fsp = spid.to_le_bytes().to_vec();
    fsp.extend(flags.to_le_bytes());
    let mut kids = vec![orec(2, spt, od::FSP, &fsp)];
    if fopt.0 > 0 {
        kids.push(orec(3, fopt.0, od::FOPT, fopt.1));
    }
    kids.extend_from_slice(tail);
    cont(od::SP_CONTAINER, 0, &kids)
}

/// The sheet's `OfficeArtDgContainer` holding `shapes` under the patriarch group.
pub fn dg(shapes: &[Vec<u8>]) -> Vec<u8> {
    let patriarch = cont(
        od::SP_CONTAINER,
        0,
        &[
            orec(1, 0, od::FSPGR, &[0; 16]),
            orec(2, 0, od::FSP, &[0, 4, 0, 0, 5, 0, 0, 0]),
        ],
    );
    let mut kids = vec![patriarch];
    kids.extend_from_slice(shapes);
    cont(
        od::DG_CONTAINER,
        1,
        &[
            orec(0, 1, od::FDG, &[0; 8]),
            cont(od::SPGR_CONTAINER, 0, &kids),
        ],
    )
}

/// An OBJ record of kind `ot` (ftCmo, then ftEnd).
pub fn obj(ot: u16, id: u16) -> Vec<u8> {
    rec(
        0x005D,
        &B::new()
            .u16(0x15)
            .u16(0x12)
            .u16(ot)
            .u16(id)
            .u16(0x6011)
            .raw(&[0; 12])
            .u16(0)
            .u16(0)
            .0,
    )
}

/// BRAI: `which` 0 name, 1 values, 2 categories; a reference when `rgce` is not empty.
fn brai(which: u8, rgce: &[u8]) -> Vec<u8> {
    let kind = if rgce.is_empty() { 1 } else { 2 };
    rec(
        0x1051,
        &B::new()
            .u8(which)
            .u8(kind)
            .u16(0)
            .u16(0)
            .u16(rgce.len() as u16)
            .raw(rgce)
            .0,
    )
}

fn series_text(s: &str) -> Vec<u8> {
    rec(0x100D, &B::new().u16(0).str8(s).0)
}

fn begin() -> Vec<u8> {
    rec(0x1033, &[])
}

fn end() -> Vec<u8> {
    rec(0x1034, &[])
}

/// A `Text` block linked to `link` (1 chart title, 2 value axis, 3 category axis).
fn text(link: u16, s: &str) -> Vec<Vec<u8>> {
    vec![
        rec(0x1025, &[0; 32]),
        begin(),
        rec(0x1027, &B::new().u16(link).u16(0).u16(0).0),
        series_text(s),
        end(),
    ]
}

/// A column chart substream: two series over `B1:B3` and `C1:C3` (categories `A1:A3`) of
/// EXTERNSHEET entry 0, the first red, the second automatic; a value axis title, a legend at
/// the right and the title "Kết quả".
pub fn column_chart_records() -> Vec<Vec<u8>> {
    let mut r = vec![
        rec(
            0x0809,
            &B::new().u16(0x0600).u16(0x0020).u32(0).u32(0).u32(0).0,
        ),
        rec(0x1002, &[0; 16]),
        begin(),
    ];
    for (i, (col, name, fill)) in [(1u16, "Doanh thu", Some(0xFFu8)), (2, "Chi phí", None)]
        .into_iter()
        .enumerate()
    {
        r.push(rec(
            0x1003,
            &B::new().u16(3).u16(1).u16(3).u16(3).u16(1).u16(0).0,
        ));
        r.push(begin());
        r.push(brai(0, &[]));
        r.push(series_text(name));
        r.push(brai(1, &area3d(0, 0, 2, col)));
        r.push(brai(2, &area3d(0, 0, 2, 0)));
        r.push(rec(
            0x1006,
            &B::new().u16(0xFFFF).u16(i as u16).u16(i as u16).u16(0).0,
        ));
        r.push(begin());
        let area = match fill {
            Some(red) => B::new()
                .u8(red)
                .u8(0)
                .u8(0)
                .u8(0)
                .raw(&[0; 4])
                .u16(1)
                .u16(0),
            None => B::new().raw(&[0; 8]).u16(1).u16(1),
        };
        r.push(rec(0x100A, &area.u16(0).u16(0).0));
        r.push(end());
        r.push(rec(0x1045, &B::new().u16(0).0));
        r.push(end());
    }
    r.extend([
        rec(0x1041, &B::new().u16(0).raw(&[0; 16]).0),
        begin(),
        rec(0x101D, &B::new().u16(0).raw(&[0; 16]).0),
        begin(),
        rec(0x1020, &B::new().u16(1).u16(1).u16(1).u16(1).0),
        end(),
        rec(0x101D, &B::new().u16(1).raw(&[0; 16]).0),
        begin(),
        rec(0x101F, &B::new().raw(&[0; 40]).u16(0x1F).0),
        rec(0x1021, &B::new().u16(1).0),
        rec(0x1007, &B::new().raw(&[0; 4]).u16(0).u16(0).u16(1).u16(0).0),
        end(),
    ]);
    r.extend(text(2, "Đồng"));
    r.extend([
        rec(0x1014, &B::new().raw(&[0; 16]).u16(0).u16(0).0),
        begin(),
        rec(0x1017, &B::new().u16(0).u16(150).u16(0).0),
        rec(0x1015, &B::new().raw(&[0; 16]).u8(3).u8(1).u16(0x1F).0),
        end(),
        end(),
    ]);
    r.extend(text(1, "Kết quả"));
    r.extend([end(), rec(0x000A, &[])]);
    r
}

/// FOPT properties: (property id, value) pairs, then complex data appended.
fn fopt(props: &[(u16, u32)], complex: &[u8]) -> (u16, Vec<u8>) {
    let mut b = Vec::new();
    for (id, v) in props {
        b.extend(id.to_le_bytes());
        b.extend(v.to_le_bytes());
    }
    b.extend_from_slice(complex);
    (props.len() as u16, b)
}

/// A group member: shape type `spt` at `rect` (left, top, right, bottom) in the group's space.
fn member(spt: u16, spid: u32, props: (u16, Vec<u8>), rect: [i32; 4], text: bool) -> Vec<u8> {
    let child: Vec<u8> = rect.iter().flat_map(|v| v.to_le_bytes()).collect();
    let mut tail = vec![
        orec(0, 0, od::CHILD_ANCHOR, &child),
        orec(0, 0, od::CLIENT_DATA, &[]),
    ];
    if text {
        tail.push(orec(0, 0, od::CLIENT_TEXTBOX, &[]));
    }
    sp(spt, spid, 0xA02, (props.0, &props.1), &tail)
}

/// Sheet `Hình khối` (X2P-F4c): a group over B2:F12 holding a rectangle filled with palette
/// colour 10 (red) and a blue arrow, then a text box "Mũi tên" with a callout outline, and
/// a freeform triangle (office-art objects, OBJ kind 0x1E) with three vertices.
pub fn shape_group_book() -> Vec<u8> {
    let group_head = {
        let group_rect: Vec<u8> = [0i32, 0, 1000, 1000]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        cont(
            od::SP_CONTAINER,
            0,
            &[
                orec(1, 0, od::FSPGR, &group_rect),
                orec(2, 0, od::FSP, &[0x00, 0x04, 0, 0, 0x01, 0x02, 0, 0]),
                orec(0, 0, od::CLIENT_ANCHOR, &anchor([1, 0, 1, 0, 5, 0, 11, 0])),
                orec(0, 0, od::CLIENT_DATA, &[]),
            ],
        )
    };
    // Fill: scheme index 10 (palette red); line: 0x00BBGGRR blue, with an end arrow.
    let rect = member(
        1,
        1025,
        fopt(&[(0x0181, 0x0800_000A)], &[]),
        [0, 0, 600, 500],
        false,
    );
    let arrow = member(
        20,
        1026,
        fopt(&[(0x01C0, 0x00FF_0000), (0x01D1, 1)], &[]),
        [100, 600, 900, 900],
        false,
    );
    let group = cont(od::SPGR_CONTAINER, 0, &[group_head, rect, arrow]);
    let tb = sp(
        41,
        1027,
        0xA00,
        (0, &[]),
        &[
            orec(0, 0, od::CLIENT_ANCHOR, &anchor([7, 0, 1, 0, 9, 0, 4, 0])),
            orec(0, 0, od::CLIENT_DATA, &[]),
            orec(0, 0, od::CLIENT_TEXTBOX, &[]),
        ],
    );
    let vertices: Vec<u8> = [3u16, 3, 0xFFF0, 0, 0, 100, 0, 50, 100]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let (n, props) = fopt(
        &[
            (0x0142, 100),
            (0x0143, 100),
            (0x0145 | 0x8000, vertices.len() as u32),
        ],
        &vertices,
    );
    let freeform = sp(
        0,
        1028,
        0xA00,
        (n, &props),
        &[
            orec(0, 0, od::CLIENT_ANCHOR, &anchor([7, 0, 6, 0, 9, 0, 10, 0])),
            orec(0, 0, od::CLIENT_DATA, &[]),
        ],
    );
    let text = "Mũi tên";
    let units: Vec<u8> = text.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let txo = B::new()
        .u16(0x0024)
        .u16(0)
        .raw(&[0; 6])
        .u16(text.encode_utf16().count() as u16)
        .u16(16)
        .u16(0)
        .raw(&[0; 4])
        .0;
    let recs = vec![
        number(0, 0, 15, 1.0),
        rec(0x00EC, &dg(&[group, tb, freeform])),
        obj(0, 1),
        obj(2, 2),
        obj(1, 3),
        obj(6, 4),
        rec(0x01B6, &txo),
        rec(0x003C, &[[1u8].as_slice(), &units].concat()),
        rec(0x003C, &[0; 16]),
        obj(0x1E, 5),
    ];
    let mut g = standard_globals();
    g.push(drawing_group());
    ole(&stream(&g, &[sheet("Hình khối", recs)]), "Workbook", &[])
}

/// Globals with one EXTERNSHEET entry for sheet 0 and the drawing group.
fn chart_globals() -> Vec<Vec<u8>> {
    let mut g = standard_globals();
    g.push(rec(0x01AE, &B::new().u16(1).u16(0x0401).0));
    g.push(rec(0x0017, &B::new().u16(1).u16(0).u16(0).u16(0).0));
    g.push(drawing_group());
    g
}

/// A chart frame shape anchored at `a`.
fn chart_shape(spid: u32, a: [u16; 8]) -> Vec<u8> {
    sp(
        201,
        spid,
        0xA00,
        (0, &[]),
        &[
            orec(0, 0, od::CLIENT_ANCHOR, &anchor(a)),
            orec(0, 0, od::CLIENT_DATA, &[]),
        ],
    )
}

/// Sheet `Nối`: a text box ("Ghi chú") and two column charts whose drawing goes on in
/// CONTINUE records the way Excel writes long drawings: after the text box's OBJ, after its
/// TXO's text and runs, and after the first chart's EOF.
pub fn continued_drawing_book() -> Vec<u8> {
    let tb = sp(
        202,
        1025,
        0xA00,
        (0, &[]),
        &[
            orec(0, 0, od::CLIENT_ANCHOR, &anchor([0, 0, 4, 0, 2, 0, 6, 0])),
            orec(0, 0, od::CLIENT_DATA, &[]),
            orec(0, 0, od::CLIENT_TEXTBOX, &[]),
        ],
    );
    let c1 = chart_shape(1026, [4, 0, 1, 0, 10, 0, 15, 0]);
    let c2 = chart_shape(1027, [4, 0, 17, 0, 10, 0, 31, 0]);
    let d = dg(&[tb, c1.clone(), c2.clone()]);
    let p3 = d.len() - c2.len();
    let p2 = p3 - c1.len();
    let p1 = p2 - 8;
    let text = "Ghi chú";
    let units: Vec<u8> = text.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let txo = B::new()
        .u16(0x0024)
        .u16(0)
        .raw(&[0; 6])
        .u16(text.encode_utf16().count() as u16)
        .u16(16)
        .u16(0)
        .raw(&[0; 4])
        .0;
    let chart = column_chart_records();
    let mut recs = vec![
        rec(0x00EC, &d[..p1]),
        obj(6, 1),
        rec(0x003C, &d[p1..p2]),
        rec(0x01B6, &txo),
        rec(0x003C, &[[1u8].as_slice(), &units].concat()),
        rec(0x003C, &[0; 16]),
        rec(0x003C, &d[p2..p3]),
        obj(5, 2),
    ];
    recs.extend(chart.iter().cloned());
    recs.push(rec(0x003C, &d[p3..]));
    recs.push(obj(5, 3));
    recs.extend(chart);
    ole(
        &stream(&chart_globals(), &[sheet("Nối", recs)]),
        "Workbook",
        &[],
    )
}

/// Sheet `Biểu đồ`: categories Q1–Q3 in A1:A3, numbers in B1:C3 and the column chart of
/// [`column_chart_records`] anchored over E2:K16.
/// [`column_chart_records`] as a pie of the first series (X2P-F4d): each point its own
/// colour (`fVaried`), point 2 green (`DataFormat` of a point), value and percent labels
/// (`AttachedLabel`) outside the slices (a linked `Text`, `dlp` 1).
pub fn pie_chart_records() -> Vec<Vec<u8>> {
    let mut r = column_chart_records();
    // One series: drop the second SERIES block (from its record to its END).
    let series: Vec<usize> = (0..r.len())
        .filter(|&i| r[i][..2] == [0x03, 0x10])
        .collect();
    let mut depth = 0;
    let mut stop = series[1];
    for (i, rec) in r.iter().enumerate().skip(series[1] + 1) {
        match rec[..2] {
            [0x33, 0x10] => depth += 1,
            [0x34, 0x10] => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            stop = i;
            break;
        }
    }
    r.drain(series[1]..=stop);
    let area = r.iter().position(|x| x[..2] == [0x0A, 0x10]).unwrap();
    r.insert(area + 1, rec(0x100C, &B::new().u16(0x0003).0));
    let point = [
        rec(0x1006, &B::new().u16(2).u16(0).u16(0).u16(0).0),
        begin(),
        rec(
            0x100A,
            &B::new()
                .u8(0)
                .u8(0x80)
                .u8(0)
                .u8(0)
                .raw(&[0; 4])
                .u16(1)
                .u16(0)
                .u16(0)
                .u16(0)
                .0,
        ),
        end(),
    ];
    let at = r.iter().position(|x| x[..2] == [0x45, 0x10]).unwrap();
    r.splice(at..at, point);
    let format = r.iter().position(|x| x[..2] == [0x14, 0x10]).unwrap();
    r[format] = rec(0x1014, &B::new().raw(&[0; 16]).u16(1).u16(0).0);
    let bar = r.iter().position(|x| x[..2] == [0x17, 0x10]).unwrap();
    r[bar] = rec(0x1019, &B::new().u16(0).u16(0).u16(0).0);
    let mut label = [0u8; 32];
    label[28] = 1;
    let text = [
        rec(0x1025, &label),
        begin(),
        rec(0x1027, &B::new().u16(4).u16(0).u16(0xFFFF).0),
        end(),
    ];
    let last = r.len() - 2;
    r.splice(last..last, text);
    r
}

/// Sheet `Bánh` with the pie of [`pie_chart_records`] over E2:K16.
pub fn pie_chart_book() -> Vec<u8> {
    let mut recs = Vec::new();
    for (row, (q, b)) in [("Q1", 10.0), ("Q2", 20.0), ("Q3", 30.0)]
        .into_iter()
        .enumerate()
    {
        let row = row as u16;
        recs.push(rec(0x0204, &B::new().u16(row).u16(0).u16(15).str16(q).0));
        recs.push(number(row, 1, 15, b));
    }
    recs.push(rec(
        0x00EC,
        &dg(&[chart_shape(1025, [4, 0, 1, 0, 10, 1023, 15, 255])]),
    ));
    recs.push(obj(5, 1));
    recs.extend(pie_chart_records());
    ole(
        &stream(&chart_globals(), &[sheet("Bánh", recs)]),
        "Workbook",
        &[],
    )
}

pub fn column_chart_book() -> Vec<u8> {
    let g = chart_globals();
    let mut recs = Vec::new();
    for (row, (q, b, c)) in [("Q1", 10.0, 4.0), ("Q2", 20.0, 8.0), ("Q3", 30.0, 12.0)]
        .into_iter()
        .enumerate()
    {
        let row = row as u16;
        recs.push(rec(0x0204, &B::new().u16(row).u16(0).u16(15).str16(q).0));
        recs.push(number(row, 1, 15, b));
        recs.push(number(row, 2, 15, c));
    }
    let chart = chart_shape(1025, [4, 0, 1, 0, 10, 1023, 15, 255]);
    recs.push(rec(0x00EC, &dg(&[chart])));
    recs.push(obj(5, 1));
    recs.extend(column_chart_records());
    ole(&stream(&g, &[sheet("Biểu đồ", recs)]), "Workbook", &[])
}
