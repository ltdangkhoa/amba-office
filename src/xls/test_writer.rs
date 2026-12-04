//! A small BIFF8 writer for synthetic test workbooks: records are assembled by hand, sheet
//! offsets are patched into BOUNDSHEET8, and the stream is wrapped in an OLE2 container.
//!
//! Compiled for tests, with `test-support`, and in debug builds (the app's QA fixtures).

pub fn rec(id: u16, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 4);
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(&(body.len() as u16).to_le_bytes());
    out.extend_from_slice(body);
    out
}

/// Little-endian body builder.
#[derive(Default)]
pub struct B(pub Vec<u8>);

impl B {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn u8(mut self, v: u8) -> Self {
        self.0.push(v);
        self
    }
    pub fn u16(mut self, v: u16) -> Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn u32(mut self, v: u32) -> Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn f64(mut self, v: f64) -> Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn raw(mut self, v: &[u8]) -> Self {
        self.0.extend_from_slice(v);
        self
    }
    /// UTF-16 characters with the option byte set to wide.
    pub fn wide(mut self, s: &str) -> Self {
        self.0.push(1);
        for u in s.encode_utf16() {
            self.0.extend_from_slice(&u.to_le_bytes());
        }
        self
    }
    pub fn str8(self, s: &str) -> Self {
        let n = s.encode_utf16().count() as u8;
        self.u8(n).wide(s)
    }
    pub fn str16(self, s: &str) -> Self {
        let n = s.encode_utf16().count() as u16;
        self.u16(n).wide(s)
    }
}

pub struct Sheet {
    pub name: String,
    pub state: u8,
    pub kind: u8,
    pub records: Vec<Vec<u8>>,
}

pub fn sheet(name: &str, records: Vec<Vec<u8>>) -> Sheet {
    Sheet {
        name: name.into(),
        state: 0,
        kind: 0,
        records,
    }
}

/// Default globals: one Arial font (plus the four BIFF placeholders), 16 style XFs and a cell
/// XF 15, then XF 16 bold, XF 17 a date (fmt 14), XF 18 a custom format 164.
pub fn standard_globals() -> Vec<Vec<u8>> {
    let mut g = vec![];
    for weight in [400u16, 400, 400, 400, 700] {
        g.push(font("Arial", 200, weight));
    }
    g.push(rec(0x041E, &B::new().u16(164).str16("#,##0.000").0));
    for _ in 0..15 {
        g.push(xf(0, 0, 0xFFF5));
    }
    g.push(xf(0, 0, 0x0001));
    g.push(xf(5, 0, 0x0001));
    g.push(xf(0, 14, 0x0001));
    g.push(xf(0, 164, 0x0001));
    g
}

pub fn font(name: &str, height: u16, weight: u16) -> Vec<u8> {
    rec(
        0x0031,
        &B::new()
            .u16(height)
            .u16(0)
            .u16(0x7FFF)
            .u16(weight)
            .u16(0)
            .u8(0)
            .u8(0)
            .u8(0)
            .u8(0)
            .str8(name)
            .0,
    )
}

pub fn xf(font: u16, fmt: u16, prot: u16) -> Vec<u8> {
    xf_full(font, fmt, prot, 0x20, 0, 0, 0)
}

/// XF with alignment byte, the two border words and the colour word.
pub fn xf_full(
    font: u16,
    fmt: u16,
    prot: u16,
    align: u8,
    b1: u32,
    b2: u32,
    colors: u16,
) -> Vec<u8> {
    rec(
        0x00E0,
        &B::new()
            .u16(font)
            .u16(fmt)
            .u16(prot)
            .u8(align)
            .u8(0)
            .u8(0)
            .u8(0)
            .u32(b1)
            .u32(b2)
            .u16(colors)
            .0,
    )
}

pub fn sst(strings: &[&str]) -> Vec<u8> {
    let mut b = B::new().u32(strings.len() as u32).u32(strings.len() as u32);
    for s in strings {
        b = b.str16(s);
    }
    rec(0x00FC, &b.0)
}

pub fn number(row: u16, col: u16, xf: u16, v: f64) -> Vec<u8> {
    rec(0x0203, &B::new().u16(row).u16(col).u16(xf).f64(v).0)
}

pub fn label_sst(row: u16, col: u16, xf: u16, i: u32) -> Vec<u8> {
    rec(0x00FD, &B::new().u16(row).u16(col).u16(xf).u32(i).0)
}

/// FORMULA with a numeric cached value.
pub fn formula(row: u16, col: u16, xf: u16, value: f64, rgce: &[u8]) -> Vec<u8> {
    formula_raw(row, col, xf, &value.to_le_bytes(), 0, rgce)
}

pub fn formula_raw(
    row: u16,
    col: u16,
    xf: u16,
    value: &[u8; 8],
    grbit: u16,
    rgce: &[u8],
) -> Vec<u8> {
    rec(
        0x0006,
        &B::new()
            .u16(row)
            .u16(col)
            .u16(xf)
            .raw(value)
            .u16(grbit)
            .u32(0)
            .u16(rgce.len() as u16)
            .raw(rgce)
            .0,
    )
}

/// Builds the stream: globals BOF, `globals`, BOUNDSHEET8 per sheet, EOF, then the sheets.
pub fn stream(globals: &[Vec<u8>], sheets: &[Sheet]) -> Vec<u8> {
    let bof = |dt: u16| {
        rec(
            0x0809,
            &B::new()
                .u16(0x0600)
                .u16(dt)
                .u16(0x0DBB)
                .u16(0x07CC)
                .u32(0)
                .u32(0x0006)
                .0,
        )
    };
    let bound = |s: &Sheet, at: u32| {
        rec(
            0x0085,
            &B::new().u32(at).u8(s.state).u8(s.kind).str8(&s.name).0,
        )
    };
    let mut head = bof(0x0005);
    for g in globals {
        head.extend_from_slice(g);
    }
    let bounds_len: usize = sheets.iter().map(|s| bound(s, 0).len()).sum();
    let mut at = head.len() + bounds_len + 4;
    let mut bodies = Vec::new();
    for s in sheets {
        head.extend(bound(s, at as u32));
        let mut body = bof(if s.kind == 2 { 0x0020 } else { 0x0010 });
        for r in &s.records {
            body.extend_from_slice(r);
        }
        body.extend(rec(0x000A, &[]));
        at += body.len();
        bodies.push(body);
    }
    head.extend(rec(0x000A, &[]));
    for b in bodies {
        head.extend(b);
    }
    head
}

/// Wraps a stream in an OLE2 file as `Workbook` (or `name`), with optional extra storages.
pub fn ole(stream: &[u8], name: &str, storages: &[&str]) -> Vec<u8> {
    let mut w = crate::cfb::Writer::new();
    w.stream(name, stream.to_vec());
    for s in storages {
        w.storage(s);
    }
    w.finish().unwrap_or_default()
}

#[cfg(any(test, feature = "test-support"))]
pub fn xls(globals: &[Vec<u8>], sheets: &[Sheet]) -> Vec<u8> {
    ole(&stream(globals, sheets), "Workbook", &[])
}

#[cfg(any(test, feature = "test-support"))]
/// A small two-sheet book: `Sổ` with A1 "Tổng" (shared string), B1 2.5, A2 a date
/// (2024-01-31), B2 `=B1*2` cached 5 and C1:D2 merged; `Data` with A1 7.
pub fn sample_book() -> Vec<u8> {
    let mut g = standard_globals();
    g.push(sst(&["Tổng"]));
    let times_two = [
        B::new().u8(0x24).u16(0).u16(1 | 0xC000).0,
        vec![0x1E, 2, 0, 0x05],
    ]
    .concat();
    let main = vec![
        label_sst(0, 0, 15, 0),
        number(0, 1, 15, 2.5),
        number(1, 0, 17, 45322.0),
        formula(1, 1, 15, 5.0, &times_two),
        rec(0x00E5, &B::new().u16(1).u16(0).u16(1).u16(2).u16(3).0),
    ];
    xls(
        &g,
        &[
            sheet("Sổ", main),
            sheet("Data", vec![number(0, 0, 15, 7.0)]),
        ],
    )
}

/// A one-sheet book with pictures: a PNG on B2:D5, a WMF on F2:G4, and a text box (not a
/// picture) on B8:C9. The drawing is split over three `MSODRAWING` records as Excel writes it,
/// the pictures are embedded in the `MSODRAWINGGROUP` BLIP store.
pub fn picture_book(png: &[u8]) -> Vec<u8> {
    picture_book_with(png, &[1, 2, 3, 4])
}

/// [`picture_book`] with `wmf` as the metafile bytes (a real WMF, or junk to test refusals).
pub fn picture_book_with(png: &[u8], wmf: &[u8]) -> Vec<u8> {
    picture_sheet(png, wmf, vec![])
}

/// [`picture_book`] with a note on B2 (author "Kris"), then `extra` records.
pub fn noted_picture_book(png: &[u8], extra: Vec<Vec<u8>>) -> Vec<u8> {
    let note = rec(
        0x001C,
        &B::new().u16(1).u16(1).u16(0).u16(4).str16("Kris").0,
    );
    picture_sheet(png, &[1, 2, 3, 4], [vec![note], extra].concat())
}

/// Sheet `Sổ`: A1 = 1 and A41 = 2 with a drawing and its OBJ between them, so other records
/// sit inside the cell table, as some writers save it.
pub fn interleaved_book() -> Vec<u8> {
    let obj = B::new()
        .u16(0x15)
        .u16(0x12)
        .u16(0x19)
        .u16(1)
        .u16(0x4011)
        .raw(&[0; 12])
        .u16(0)
        .u16(0)
        .0;
    let records = vec![
        number(0, 0, 15, 1.0),
        rec(0x00EC, &[0x0F, 0, 2, 0xF0, 0, 0, 0, 0]),
        rec(0x005D, &obj),
        number(40, 0, 15, 2.0),
    ];
    ole(
        &stream(&standard_globals(), &[sheet("Sổ", records)]),
        "Workbook",
        &[],
    )
}

/// [`picture_book_with`], with `extra` records after the drawing.
pub fn picture_sheet(png: &[u8], wmf: &[u8], extra: Vec<Vec<u8>>) -> Vec<u8> {
    use crate::doc::test_draw::Img;
    use crate::odraw::records::types as od;
    use crate::ppt::test_writer::{cont, rec as orec};

    let mut g = standard_globals();
    let store = cont(
        od::BSTORE_CONTAINER,
        2,
        &[Img::Png.fbse(png, true, 0), Img::Wmf.fbse(wmf, true, 0)],
    );
    g.push(rec(
        0x00EB,
        &cont(od::DGG_CONTAINER, 0, &[orec(0, 0, 0xF006, &[0; 16]), store]),
    ));
    let alt: Vec<u8> = "Logo công ty"
        .encode_utf16()
        .chain([0])
        .flat_map(|u| u.to_le_bytes())
        .collect();
    let shape = |spt: u16, spid: u32, props: &[(u16, u32)], complex: &[u8], a: [u16; 8]| {
        let mut fsp = spid.to_le_bytes().to_vec();
        fsp.extend(0xA00u32.to_le_bytes());
        let mut fopt = Vec::new();
        for (id, v) in props {
            fopt.extend(id.to_le_bytes());
            fopt.extend(v.to_le_bytes());
        }
        fopt.extend(complex);
        let mut anchor = 0u16.to_le_bytes().to_vec();
        for v in a {
            anchor.extend(v.to_le_bytes());
        }
        cont(
            od::SP_CONTAINER,
            0,
            &[
                orec(2, spt, od::FSP, &fsp),
                orec(3, props.len() as u16, od::FOPT, &fopt),
                orec(0, 0, od::CLIENT_ANCHOR, &anchor),
            ],
        )
    };
    let shapes = [
        shape(
            75,
            1025,
            &[(0x4104, 1), (0x8381, alt.len() as u32)],
            &alt,
            [1, 0, 1, 0, 3, 512, 4, 128],
        ),
        shape(75, 1026, &[(0x4104, 2)], &[], [5, 0, 1, 0, 6, 0, 3, 0]),
        shape(202, 1027, &[], &[], [1, 0, 7, 0, 2, 0, 8, 0]),
    ];
    let patriarch = cont(
        od::SP_CONTAINER,
        0,
        &[
            orec(1, 0, od::FSPGR, &[0; 16]),
            orec(2, 0, od::FSP, &[0, 4, 0, 0, 5, 0, 0, 0]),
        ],
    );
    let mut group = vec![patriarch];
    group.extend(shapes.iter().cloned());
    let dg = cont(
        od::DG_CONTAINER,
        1,
        &[
            orec(0, 1, od::FDG, &[0; 8]),
            cont(od::SPGR_CONTAINER, 0, &group),
        ],
    );
    let total = dg.len();
    let o3 = total - shapes[2].len();
    let o2 = o3 - shapes[1].len();
    // OBJ: ftCmo of a picture (object type 8) or a text box (6), then ftEnd.
    let obj = |ot: u16, id: u16| {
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
    };
    let mut records = vec![number(0, 0, 15, 1.0)];
    for (part, ot, id) in [
        (&dg[..o2], 8u16, 1u16),
        (&dg[o2..o3], 8, 2),
        (&dg[o3..], 6, 3),
    ] {
        records.push(rec(0x00EC, part));
        records.push(obj(ot, id));
    }
    records.extend(extra);
    ole(&stream(&g, &[sheet("Hình", records)]), "Workbook", &[])
}

/// Sheet `Ghi chú` with a text box over F2:H6 (centred "Xin chào" / "Excel 97") and an
/// oval over B8:C10, each with its OBJ, the text box with its TXO (X2P-F4).
pub fn text_box_book() -> Vec<u8> {
    use crate::odraw::records::types as od;
    use crate::ppt::test_writer::{cont, rec as orec};

    let mut g = standard_globals();
    g.push(rec(
        0x00EB,
        &cont(od::DGG_CONTAINER, 0, &[orec(0, 0, 0xF006, &[0; 16])]),
    ));
    let shape = |spt: u16, spid: u32, a: [u16; 8], text: bool| {
        let mut fsp = spid.to_le_bytes().to_vec();
        fsp.extend(0xA00u32.to_le_bytes());
        let mut anchor = 0u16.to_le_bytes().to_vec();
        for v in a {
            anchor.extend(v.to_le_bytes());
        }
        let mut kids = vec![
            orec(2, spt, od::FSP, &fsp),
            // Fill colour (0x0181): CCFFFF, stored as 0x00BBGGRR.
            orec(3, 1, od::FOPT, &[0x81, 0x01, 0xCC, 0xFF, 0xFF, 0x00]),
            orec(0, 0, od::CLIENT_ANCHOR, &anchor),
            orec(0, 0, od::CLIENT_DATA, &[]),
        ];
        if text {
            kids.push(orec(0, 0, od::CLIENT_TEXTBOX, &[]));
        }
        cont(od::SP_CONTAINER, 0, &kids)
    };
    let tb = shape(202, 1025, [5, 0, 1, 0, 7, 1023, 5, 255], true);
    let oval = shape(3, 1026, [1, 0, 7, 0, 2, 1023, 9, 255], false);
    let oval_len = oval.len();
    let patriarch = cont(
        od::SP_CONTAINER,
        0,
        &[
            orec(1, 0, od::FSPGR, &[0; 16]),
            orec(2, 0, od::FSP, &[0, 4, 0, 0, 5, 0, 0, 0]),
        ],
    );
    let dg = cont(
        od::DG_CONTAINER,
        1,
        &[
            orec(0, 1, od::FDG, &[0; 8]),
            cont(od::SPGR_CONTAINER, 0, &[patriarch, tb.clone(), oval]),
        ],
    );
    let at_oval = dg.len() - oval_len;
    let obj = |ot: u16, id: u16| {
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
    };
    let text = "Xin chào\nExcel 97";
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
    let records = vec![
        number(0, 0, 15, 1.0),
        rec(0x00EC, &dg[..at_oval]),
        obj(6, 1),
        rec(0x01B6, &txo),
        rec(0x003C, &[[1u8].as_slice(), &units].concat()),
        rec(0x003C, &[0; 16]),
        rec(0x00EC, &dg[at_oval..]),
        obj(3, 2),
    ];
    ole(&stream(&g, &[sheet("Ghi chú", records)]), "Workbook", &[])
}

/// ptgArea3d (absolute) through EXTERNSHEET entry `ixti`, rows `r0..=r1` of column `col`.
pub fn area3d(ixti: u16, r0: u16, r1: u16, col: u16) -> Vec<u8> {
    B::new()
        .u8(0x3B)
        .u16(ixti)
        .u16(r0)
        .u16(r1)
        .u16(col)
        .u16(col)
        .0
}

/// An embedded chart substream whose one series takes its values from `rgce` (BRAI).
pub fn chart_records(rgce: &[u8]) -> Vec<Vec<u8>> {
    let brai = B::new().u8(1).u8(2).u16(0).u16(0).u16(rgce.len() as u16);
    vec![
        rec(
            0x0809,
            &B::new().u16(0x0600).u16(0x0020).u32(0).u32(0).u32(0).0,
        ),
        rec(0x1051, &brai.raw(rgce).0),
        rec(0x000A, &[]),
    ]
}

/// A HORIZONTALPAGEBREAKS record: a page starts at each row of `rows`, across all columns.
pub fn row_breaks(rows: &[u16]) -> Vec<u8> {
    let mut b = B::new().u16(rows.len() as u16);
    for &r in rows {
        b = b.u16(r).u16(0).u16(255);
    }
    rec(0x001B, &b.0)
}

/// Sheet `Biểu đồ`: A1:A3 = 1, 2, 3, a page break before row 3 and an embedded chart whose
/// series reads `'Biểu đồ'!$A$1:$A$3`.
pub fn chart_book() -> Vec<u8> {
    let mut g = standard_globals();
    g.push(rec(0x01AE, &B::new().u16(1).u16(0x0401).0));
    g.push(rec(0x0017, &B::new().u16(1).u16(0).u16(0).u16(0).0));
    let mut recs = vec![
        number(0, 0, 15, 1.0),
        number(1, 0, 15, 2.0),
        number(2, 0, 15, 3.0),
        row_breaks(&[2]),
    ];
    recs.extend(chart_records(&area3d(0, 0, 2, 0)));
    ole(&stream(&g, &[sheet("Biểu đồ", recs)]), "Workbook", &[])
}

/// One `SqRefU` rectangle: first row, last row, first column, last column.
fn sqref1(r: [u16; 4]) -> Vec<u8> {
    B::new().u16(1).u16(r[0]).u16(r[1]).u16(r[2]).u16(r[3]).0
}

/// Sheet `Lọc`: A1:A4 = 0, 1, 2, 3 under an autofilter on A1:B4 (its `_FilterDatabase`
/// name), a list validation on B2:B4 from `$D$1:$D$3`, and a conditional format on A2:A4
/// whose rule is `A2>1` written from A2.
pub fn ranges_book() -> Vec<u8> {
    let mut g = standard_globals();
    g.push(rec(0x01AE, &B::new().u16(1).u16(0x0401).0));
    g.push(rec(0x0017, &B::new().u16(1).u16(0).u16(0).u16(0).0));
    let filter = B::new().u8(0x3B).u16(0).u16(0).u16(3).u16(0).u16(1).0;
    g.push(rec(
        0x0018,
        &B::new()
            .u16(0x0021)
            .u8(0)
            .u8(1)
            .u16(filter.len() as u16)
            .u16(0)
            .u16(1)
            .u32(0)
            .u8(0)
            .u8(0x0D)
            .raw(&filter)
            .0,
    ));
    let mut recs: Vec<Vec<u8>> = (0..4).map(|r| number(r, 0, 15, r as f64)).collect();
    let list = B::new().u8(0x25).u16(0).u16(2).u16(3).u16(3).0;
    let mut dv = B::new().u32(0x0003);
    for _ in 0..4 {
        dv = dv.u16(1).u8(0).u8(0);
    }
    let dv = dv
        .u16(list.len() as u16)
        .u16(0)
        .raw(&list)
        .u16(0)
        .u16(0)
        .raw(&sqref1([1, 3, 1, 1]));
    let rule = B::new()
        .u8(0x44)
        .u16(1)
        .u16(0xC000)
        .u8(0x1E)
        .u16(1)
        .u8(0x0D)
        .0;
    recs.extend([
        rec(0x009D, &B::new().u16(2).0),
        rec(
            0x01B0,
            &B::new()
                .u16(1)
                .u16(2)
                .u16(1)
                .u16(3)
                .u16(0)
                .u16(0)
                .raw(&sqref1([1, 3, 0, 0]))
                .0,
        ),
        rec(
            0x01B1,
            &B::new()
                .u8(2)
                .u8(0)
                .u16(rule.len() as u16)
                .u16(0)
                .u32(0)
                .u16(0)
                .raw(&rule)
                .0,
        ),
        rec(
            0x01B2,
            &B::new().u16(0).u32(0).u32(0).u32(u32::MAX).u32(1).0,
        ),
        rec(0x01BE, &dv.0),
    ]);
    ole(&stream(&g, &[sheet("Lọc", recs)]), "Workbook", &[])
}

/// A CFVO threshold: a formula keeps only its tokens, the minimum (2) and maximum (3) nothing,
/// other types a number.
pub fn cfvo(kind: u8, rgce: &[u8]) -> Vec<u8> {
    let b = B::new().u8(kind).u16(rgce.len() as u16).raw(rgce);
    if rgce.is_empty() && !matches!(kind, 2 | 3) {
        b.raw(&0.0f64.to_le_bytes()).0
    } else {
        b.0
    }
}

/// A CF12 rule of type `ct` without formulas or format, whose CFGradient, CFDatabar or
/// CFMultistate is `ct_body`.
pub fn cf12(ct: u8, ct_body: &[u8]) -> Vec<u8> {
    let b = B::new()
        .u16(0x087A)
        .u16(0)
        .raw(&[0; 8])
        .u8(ct)
        .u8(0)
        .u16(0)
        .u16(0)
        .u32(0)
        .u16(0)
        .u16(0)
        .u8(0)
        .u16(1)
        .u16(0)
        .u8(16)
        .raw(&[0; 16])
        .raw(ct_body);
    rec(0x087A, &b.0)
}

/// A two-point colour scale from the lowest value to the value of the cell `max`.
pub fn colour_scale(max: &[u8]) -> Vec<u8> {
    let mut b = B::new().u16(0).u8(0).u8(2).u8(2).u8(0);
    b = b.raw(&cfvo(2, &[])).raw(&[0; 8]);
    b = b.raw(&cfvo(7, max)).raw(&[0; 8]);
    for _ in 0..2 {
        b = b.raw(&[0; 24]);
    }
    cf12(3, &b.0)
}

/// A data bar from the lowest value to the value of the cell `max`.
pub fn data_bar(max: &[u8]) -> Vec<u8> {
    let b = B::new()
        .u16(0)
        .u8(0)
        .u8(2)
        .u8(0)
        .u8(100)
        .raw(&[0; 16])
        .raw(&cfvo(2, &[]))
        .raw(&cfvo(7, max));
    cf12(4, &b.0)
}

/// A CONDFMT12 over one rectangle with `rules` CF12 rules.
pub fn condfmt12(r: [u16; 4], rules: u16) -> Vec<u8> {
    let b = B::new()
        .u16(0x0879)
        .u16(0)
        .raw(&[0; 8])
        .u16(rules)
        .u16(2)
        .u16(r[0])
        .u16(r[1])
        .u16(r[2])
        .u16(r[3])
        .raw(&sqref1(r));
    rec(0x0879, &b.0)
}

/// `ptgRef` to the absolute cell (`row`, `col`).
pub fn abs_ref(row: u16, col: u16) -> Vec<u8> {
    B::new().u8(0x24).u16(row).u16(col).0
}

/// BIN34: `Thang` with A1:B5 numbers, a colour scale on A1:A5 up to $A$5 and a data bar on
/// B1:B5 up to $B$5.
pub fn scales_book() -> Vec<u8> {
    let mut recs: Vec<Vec<u8>> = (0..5)
        .flat_map(|r| {
            [
                number(r, 0, 15, r as f64 + 1.0),
                number(r, 1, 15, r as f64 * 2.0),
            ]
        })
        .collect();
    recs.extend([
        condfmt12([0, 4, 0, 0], 1),
        colour_scale(&abs_ref(4, 0)),
        condfmt12([0, 4, 1, 1], 1),
        data_bar(&abs_ref(4, 1)),
    ]);
    ole(
        &stream(&standard_globals(), &[sheet("Thang", recs)]),
        "Workbook",
        &[],
    )
}

/// An SxView body ([MS-XLS] 2.4.310) for a pivot `name` on `area` (rows, then columns) with
/// one row field and one data field, reading cache 0.
pub fn sxview(area: [u16; 4], pages: u16, name: &str) -> Vec<u8> {
    let data = "Values";
    B::new()
        .u16(area[0])
        .u16(area[1])
        .u16(area[2])
        .u16(area[3])
        .u16(area[0] + 1) // rwFirstHead
        .u16(area[0] + 1) // rwFirstData
        .u16(area[2] + 1) // colFirstData
        .u16(0) // iCache
        .u16(0)
        .u16(1) // sxaxis4Data: rows
        .u16(0xFFFF)
        .u16(2 + pages) // cDim
        .u16(1) // cDimRw
        .u16(0) // cDimCol
        .u16(pages)
        .u16(1) // cDimData
        .u16(area[1] - area[0])
        .u16(1)
        .u16(0x0208)
        .u16(0)
        .u16(name.encode_utf16().count() as u16)
        .u16(data.len() as u16)
        .wide(name)
        .wide(data)
        .0
}

/// A pivot table's records on its sheet: SxView on `area`, then its field, item, line and
/// data records (copied byte for byte by every edit).
pub fn pivot_view(area: [u16; 4], pages: u16, name: &str) -> Vec<Vec<u8>> {
    let mut out = vec![
        rec(0x00B0, &sxview(area, pages, name)),
        // Sxvd + SXVI × 2: the row field and its items; then the data field.
        rec(0x00B1, &B::new().u16(1).u16(1).u16(1).u16(2).u16(0xFFFF).0),
        rec(0x00B2, &B::new().u16(0).u16(0).u16(0).u16(0xFFFF).0),
        rec(0x00B2, &B::new().u16(1).u16(0).u16(1).u16(0xFFFF).0),
        rec(0x00B1, &B::new().u16(8).u16(0).u16(0).u16(0).u16(0xFFFF).0),
        rec(0x00B4, &B::new().u16(0).0),
    ];
    for _ in 0..pages {
        out.push(rec(0x00B6, &B::new().u16(0).u16(0).u16(0x7FFD).0));
    }
    out.push(rec(
        0x00C5,
        &B::new()
            .u16(1)
            .u16(0)
            .u16(0)
            .u16(0)
            .u16(0)
            .u16(0)
            .u16(13)
            .wide("Sum of Amount")
            .0,
    ));
    out.push(rec(0x00B5, &[0, 0, 1, 0, 0, 0, 0, 0, 0, 0]));
    out.push(rec(0x00F1, &[0; 24]));
    out
}

/// Pivot cache records in the globals: SXStreamID, SXVS (a sheet range) and DConRef on
/// `source` (rows, then columns) of `sheet` in this workbook.
pub fn pivot_cache(sheet: &str, source: [u16; 4]) -> Vec<Vec<u8>> {
    let path: String = std::iter::once('\u{2}').chain(sheet.chars()).collect();
    vec![
        rec(0x00D5, &B::new().u16(1).0),
        rec(0x00E3, &B::new().u16(1).0),
        rec(
            0x0051,
            &B::new()
                .u16(source[0])
                .u16(source[1])
                .u8(source[2] as u8)
                .u8(source[3] as u8)
                .u16(path.encode_utf16().count() as u16)
                .wide(&path)
                .raw(&[0, 0])
                .0,
        ),
    ]
}

/// A book with a pivot table (X2P-P3): `Data` A1:B5 is the source (amounts), `Pivot` holds
/// the table `Doanh thu` on B4:C7 with its shown cells, and a number in A1.
pub fn pivot_book() -> Vec<u8> {
    let mut g = standard_globals();
    g.extend(pivot_cache("Data", [0, 4, 0, 1]));
    let data: Vec<Vec<u8>> = (0..5u16)
        .flat_map(|r| {
            [
                number(r, 0, 15, r as f64),
                number(r, 1, 15, 10.0 * r as f64),
            ]
        })
        .collect();
    let mut pivot = vec![number(0, 0, 15, 1.0)];
    for r in 3..=6u16 {
        pivot.push(number(r, 1, 15, r as f64));
        pivot.push(number(r, 2, 15, 100.0 + r as f64));
    }
    pivot.extend(pivot_view([3, 6, 1, 2], 0, "Doanh thu"));
    let stream = stream(&g, &[sheet("Pivot", pivot), sheet("Data", data)]);
    ole(&stream, "Workbook", &["_SX_DB_CUR"])
}

#[path = "test_writer_cf.rs"]
mod cf;
pub use cf::{cf_book, cf_cell_is, dxfn_fill, plain_data_bar};
