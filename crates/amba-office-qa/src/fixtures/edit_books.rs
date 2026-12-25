//! The books of the editing sweep (`x-edit-sweep`): fifteen made-up workbooks of a small
//! Vietnamese company, each mixing what real files mix (several sheets with cross-sheet
//! formulas, defined names, merged cells, frozen panes, autofilter, hidden rows and columns,
//! tables, conditional formats, list validation, VND / date / percent formats, shared and array
//! and spill formulas, comments, links, charts, a few thousand rows, styles bloat). The helpers
//! and the registry are here; the recipes are in `edit_books_1` and `edit_books_2`. The fixture
//! kinds are `xlsx-edit-<name>`.

use std::io::{Read, Write};
use std::path::Path;

use rust_xlsxwriter::{
    ExcelDateTime, Format, FormatAlign, FormatBorder, Formula, Worksheet, XlsxError,
};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

/// A workbook recipe writing its file to the path.
pub type Recipe = fn(&Path) -> Result<(), XlsxError>;

/// The formats every recipe uses.
pub(super) struct Fm {
    pub money: Format,
    pub money_b: Format,
    pub date: Format,
    pub pct: Format,
    pub int: Format,
    pub bold: Format,
    pub head: Format,
    pub title: Format,
    pub wrap: Format,
}

impl Fm {
    pub fn new() -> Self {
        let head = Format::new()
            .set_bold()
            .set_background_color(0xD9E1F2)
            .set_border(FormatBorder::Thin)
            .set_align(FormatAlign::Center);
        Fm {
            money: Format::new().set_num_format("#,##0\\ \"₫\""),
            money_b: Format::new()
                .set_num_format("#,##0\\ \"₫\"")
                .set_bold()
                .set_border_top(FormatBorder::Thin),
            date: Format::new().set_num_format("dd/mm/yyyy"),
            pct: Format::new().set_num_format("0.0%"),
            int: Format::new().set_num_format("#,##0"),
            bold: Format::new().set_bold(),
            head,
            title: Format::new()
                .set_bold()
                .set_font_size(14)
                .set_align(FormatAlign::Center),
            wrap: Format::new().set_text_wrap(),
        }
    }
}

/// A small deterministic generator, so the corpus is the same on every run.
pub(super) struct Rng(pub u64);

impl Rng {
    pub fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % n.max(1)
    }
    pub fn between(&mut self, lo: u32, hi: u32) -> u32 {
        lo + self.below((hi - lo + 1) as usize) as u32
    }
}

pub(super) const KHACH: [&str; 8] = [
    "Công ty TNHH Minh Phát",
    "Cửa hàng Tạp Hoá Bốn Mùa",
    "Nguyễn Thị Thuỳ Dương",
    "Công ty CP Thương mại Hoàng Long",
    "Trần Quốc Việt",
    "Đại lý Phương Nam",
    "Lê Hoàng Phương",
    "Siêu thị Mini Bình An",
];
pub(super) const SP: [&str; 8] = [
    "Gạo thơm 5kg",
    "Dầu ăn chai 1L",
    "Nước mắm Phú Quốc",
    "Cà phê Buôn Ma Thuột",
    "Trà Thái Nguyên",
    "Đường tinh luyện",
    "Mì gói chua cay",
    "Sữa tươi có đường",
];
pub(super) const GIA: [u32; 8] = [
    165_000, 58_000, 72_000, 135_000, 98_000, 24_000, 4_500, 32_000,
];
pub(super) const NHAN_VIEN: [&str; 8] = [
    "Nguyễn Văn An",
    "Trần Thị Bích",
    "Lê Quang Huy",
    "Phạm Minh Châu",
    "Võ Thị Hồng Nhung",
    "Đặng Thành Long",
    "Bùi Thu Hà",
    "Hoàng Gia Bảo",
];
pub(super) const PHONG: [&str; 4] = ["Kinh doanh", "Kế toán", "Kho vận", "Hành chính"];

/// A formula with its cached result.
pub(super) fn fx(
    ws: &mut Worksheet,
    r: u32,
    c: u16,
    f: &str,
    result: impl ToString,
    fmt: &Format,
) -> Result<(), XlsxError> {
    ws.write_formula_with_format(r, c, Formula::new(f).set_result(result.to_string()), fmt)?;
    Ok(())
}

/// A header row.
pub(super) fn heads(
    ws: &mut Worksheet,
    row: u32,
    names: &[&str],
    fmt: &Format,
) -> Result<(), XlsxError> {
    for (c, n) in names.iter().enumerate() {
        ws.write_string_with_format(row, c as u16, *n, fmt)?;
    }
    Ok(())
}

/// A date in October-December 2026, `n` days from the 1st of October.
pub(super) fn day(n: u32) -> Result<ExcelDateTime, XlsxError> {
    ExcelDateTime::from_ymd(2026, 10 + ((n / 28) % 3) as u8, 1 + (n % 28) as u8)
}

/// Rewrites one part of the `.xlsx` at `path` through `f` (the other parts are kept).
pub(super) fn rewrite_part(
    path: &Path,
    part: &str,
    f: impl FnOnce(String) -> String,
) -> Result<(), XlsxError> {
    let io = |e: std::io::Error| XlsxError::IoError(e);
    let zerr = |e: zip::result::ZipError| XlsxError::IoError(std::io::Error::other(e.to_string()));
    let mut zip = ZipArchive::new(std::fs::File::open(path).map_err(io)?).map_err(zerr)?;
    let mut parts = Vec::new();
    for i in 0..zip.len() {
        let mut e = zip.by_index(i).map_err(zerr)?;
        let mut body = Vec::new();
        e.read_to_end(&mut body).map_err(io)?;
        parts.push((e.name().map_err(zerr)?.to_string(), body));
    }
    drop(zip);
    let mut out = ZipWriter::new(std::fs::File::create(path).map_err(io)?);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut f = Some(f);
    for (name, body) in parts {
        let body = if name == part {
            f.take().map_or(body.clone(), |f| {
                f(String::from_utf8_lossy(&body).into_owned()).into_bytes()
            })
        } else {
            body
        };
        out.start_file(name, opts).map_err(zerr)?;
        out.write_all(&body).map_err(io)?;
    }
    out.finish().map_err(zerr)?;
    Ok(())
}

/// Turns the plain formulas of column `letter`, rows `r0..=r1` (1-based), into one shared
/// formula (as a filled-down column is saved); `text(r)` is the formula of row `r`.
pub(super) fn share_column(
    path: &Path,
    part: &str,
    letter: &str,
    r0: u32,
    r1: u32,
    si: u32,
    text: impl Fn(u32) -> String,
) -> Result<(), XlsxError> {
    rewrite_part(path, part, |mut xml| {
        for r in r0..=r1 {
            let Some(at) = xml.find(&format!("<c r=\"{letter}{r}\"")) else {
                continue;
            };
            let plain = format!("<f>{}</f>", text(r));
            let Some(rel) = xml[at..].find(&plain) else {
                continue;
            };
            let new = if r == r0 {
                format!(
                    "<f t=\"shared\" ref=\"{letter}{r0}:{letter}{r1}\" si=\"{si}\">{}</f>",
                    text(r)
                )
            } else {
                format!("<f t=\"shared\" si=\"{si}\"/>")
            };
            xml.replace_range(at + rel..at + rel + plain.len(), &new);
        }
        xml
    })
}

/// Every corpus recipe `(name, recipe)`, in order.
pub fn books() -> Vec<(&'static str, Recipe)> {
    use super::edit_books_1 as a;
    use super::edit_books_2 as b;
    vec![
        ("ban-hang", a::ban_hang),
        ("so-quy", a::so_quy),
        ("bctc", a::bctc),
        ("luong", a::luong),
        ("ton-kho", a::ton_kho),
        ("cong-no", a::cong_no),
        ("ngan-sach", a::ngan_sach),
        ("bang-gia", a::bang_gia),
        ("cham-cong", b::cham_cong),
        ("du-an", b::du_an),
        ("kpi", b::kpi),
        ("so-cai-12-thang", b::so_cai),
        ("hoa-don", b::hoa_don),
        ("nhat-ky-dai", b::nhat_ky_dai),
        ("excel-bloat", b::excel_bloat),
    ]
}

/// Fixture kind `xlsx-edit-<name>`, or None for any other kind.
pub fn xlsx_edit(kind: &str, path: &Path) -> Option<Result<(), String>> {
    let name = kind.strip_prefix("xlsx-edit-")?;
    let (_, recipe) = books().into_iter().find(|(n, _)| *n == name)?;
    Some(recipe(path).map_err(|e| e.to_string()))
}
