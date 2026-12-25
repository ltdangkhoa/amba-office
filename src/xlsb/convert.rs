//! The package and workbook part: finds the parts through the relationships, reads the
//! workbook globals (sheets, 1904 dates, active sheet, external sheets, defined names), the
//! shared strings, the styles and every worksheet, and writes the xlsx package with the
//! `.xls` converter's writer.

use std::collections::HashMap;

use crate::verifier::package::{rels_path, resolve_target};
use crate::verifier::xml;

use super::ptg12::{self, Ctx, Sup};
use super::records::{known, rt, Rd, Records};
use super::sheet::{self, Budget, Refs};
use super::styles::{self, font_index, Palette};
use super::{Converted, Report, Unsupported, XlsbError};
use crate::xls::globals::{Book, DefinedName, NameOut, RichText, SheetKind, SheetMeta, SupBook};
use crate::xlsx::style_table::Theme;
use crate::zip_limits::{self, Limits};

/// The largest `.bin` part read, uncompressed (the shared package default, 256 MB).
pub(super) const MAX_PART_BYTES: u64 = Limits::DEFAULT.max_part_bytes;
/// The largest XML part (relationships, theme) read.
const MAX_XML_BYTES: u64 = 16 * 1024 * 1024;

const BUILTIN_PREFIX: &str = "_xlnm.";

type Zip<'a> = zip::ZipArchive<std::io::Cursor<&'a [u8]>>;

/// The zip package with a running total of the bytes read from it.
pub(super) struct Package<'a> {
    zip: Zip<'a>,
    read: u64,
}

impl<'a> Package<'a> {
    pub(super) fn open(bytes: &'a [u8]) -> Result<Self, XlsbError> {
        if !bytes.starts_with(b"PK") {
            let limits = crate::cfb::Limits::default();
            return Err(match crate::cfb::Compound::open(bytes, &limits) {
                Ok(f) if f.contains("EncryptedPackage") => XlsbError::Encrypted,
                _ => XlsbError::NotXlsb,
            });
        }
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
            .map_err(|e| XlsbError::Corrupt(e.to_string()))?;
        zip_limits::check_archive(&mut zip, &Limits::DEFAULT)
            .map_err(|e| XlsbError::Corrupt(e.to_string()))?;
        Ok(Self { zip, read: 0 })
    }

    /// A part, `None` when absent; an error when it is larger than `max` or the package
    /// goes over the shared [`Limits::DEFAULT`] (1 GB in all, ratio 200:1).
    pub(super) fn part(&mut self, name: &str, max: u64) -> Result<Option<Vec<u8>>, XlsbError> {
        let Ok(mut file) = self.zip.by_name(name) else {
            return Ok(None);
        };
        let limits = Limits::DEFAULT.with_max_part_bytes(max);
        zip_limits::read_entry_limited(&mut file, &limits, &mut self.read)
            .map(Some)
            .map_err(|e| XlsbError::Corrupt(e.to_string()))
    }

    fn has_vba(&self) -> bool {
        self.zip
            .file_names()
            .filter_map(Result::ok)
            .any(|n| n.ends_with("vbaProject.bin"))
    }

    /// (id, type, resolved target) of each relationship of `part`.
    pub(super) fn rels(&mut self, part: &str) -> Result<Vec<(String, String, String)>, XlsbError> {
        let Some(raw) = self.part(&rels_path(part), MAX_XML_BYTES)? else {
            return Ok(Vec::new());
        };
        let doc = xml::parse(&raw).map_err(|e| XlsbError::Corrupt(format!("{part} rels: {e}")))?;
        Ok(doc
            .root
            .els()
            .filter_map(|r| {
                let target = r.get("Target")?;
                let target = if r.get("TargetMode") == Some("External") {
                    target.to_string()
                } else {
                    resolve_target(part, target)
                };
                Some((
                    r.get("Id")?.to_string(),
                    r.get("Type").unwrap_or_default().to_string(),
                    target,
                ))
            })
            .collect())
    }
}

/// One BrtBundleSh: name, visibility and relationship id.
struct BundleSheet {
    name: String,
    state: u8,
    rel: Option<String>,
}

/// One BrtName before its formula is decoded.
struct RawName {
    name: String,
    local: Option<u32>,
    hidden: bool,
    function: bool,
    rgce: Vec<u8>,
    rgcb: Vec<u8>,
}

/// The decoded workbook part.
#[derive(Default)]
struct Globals {
    date1904: bool,
    active: u32,
    sheets: Vec<BundleSheet>,
    sups: Vec<Sup>,
    xti: Vec<(u32, i32, i32)>,
    names: Vec<RawName>,
}

pub(super) fn run(bytes: &[u8]) -> Result<Converted, XlsbError> {
    let mut pkg = Package::open(bytes)?;
    let root = pkg.rels("")?;
    let book_part = root
        .iter()
        .find(|r| r.1.ends_with("/officeDocument"))
        .map(|r| r.2.clone())
        .unwrap_or_else(|| "xl/workbook.bin".to_string());
    if !book_part.ends_with(".bin") {
        return Err(XlsbError::NotXlsb);
    }
    let book_bytes = pkg
        .part(&book_part, MAX_PART_BYTES)?
        .ok_or(XlsbError::NotXlsb)?;
    let mut report = Report {
        macros_dropped: pkg.has_vba(),
        ..Report::default()
    };
    let globals = workbook(&book_bytes, &mut report)?;
    let rels = pkg.rels(&book_part)?;
    let rel_of = |kind: &str| {
        rels.iter()
            .find(|r| r.1.ends_with(kind))
            .map(|r| r.2.clone())
    };

    let theme = match rel_of("/theme") {
        Some(p) => pkg
            .part(&p, MAX_XML_BYTES)?
            .and_then(|x| Theme::parse(&x).ok())
            .unwrap_or_else(Theme::office),
        None => Theme::office(),
    };
    let mut palette = Palette::new(&theme);
    let styles = match rel_of("/styles") {
        Some(p) => match pkg.part(&p, MAX_PART_BYTES)? {
            Some(data) => {
                report.opaque_records += count_opaque(&data)?;
                styles::read(&data, &mut palette)?
            }
            None => styles::Styles::default(),
        },
        None => styles::Styles::default(),
    };
    let sst = match rel_of("/sharedStrings") {
        Some(p) => match pkg.part(&p, MAX_PART_BYTES)? {
            Some(data) => {
                report.opaque_records += count_opaque(&data)?;
                shared_strings(&data)?
            }
            None => Vec::new(),
        },
        None => Vec::new(),
    };

    let sheet_names: Vec<String> = globals.sheets.iter().map(|s| s.name.clone()).collect();
    let name_texts: Vec<String> = globals.names.iter().map(|n| n.name.clone()).collect();
    let refs = Refs {
        sheets: &sheet_names,
        names: &name_texts,
        xti: &globals.xti,
        sups: &globals.sups,
    };
    let mut budget = Budget {
        cells: 0,
        xfs: styles.xfs.len(),
        strings: sst.len(),
    };
    let mut metas = Vec::with_capacity(globals.sheets.len());
    let mut sheets = Vec::with_capacity(globals.sheets.len());
    let mut notes = Vec::new();
    let mut threads = super::threads::Found::default();
    let by_id = by_id(&rels);
    for s in &globals.sheets {
        let rel = s.rel.as_deref().and_then(|id| by_id.get(id));
        let kind = match rel {
            Some(r) if r.1.ends_with("/worksheet") => SheetKind::Worksheet,
            Some(r) if r.1.ends_with("/chartsheet") => SheetKind::Chart,
            _ => SheetKind::Macro,
        };
        let parsed = match (kind, rel) {
            (SheetKind::Worksheet, Some(r)) => {
                let data = pkg
                    .part(&r.2, MAX_PART_BYTES)?
                    .ok_or_else(|| XlsbError::Corrupt(format!("{} is missing", r.2)))?;
                let parsed = sheet::read(&data, &s.name, &refs, &mut budget, &mut report)?;
                let found = sheet_notes(&mut pkg, &r.2, &data, &mut report)?;
                notes.push((s.name.clone(), found));
                super::threads::read_sheet(&mut pkg, &s.name, &r.2, &mut threads)?;
                parsed
            }
            _ => {
                report.emptied_sheets.push(s.name.clone());
                Default::default()
            }
        };
        sheets.push(parsed);
        metas.push(SheetMeta {
            name: s.name.clone(),
            state: s.state,
            kind,
            offset: 0,
        });
    }
    if metas.is_empty() {
        return Err(XlsbError::Corrupt("the workbook has no sheets".into()));
    }
    let defined = defined_names(&globals, &refs, &mut report);
    let book = Book {
        date1904: globals.date1904,
        macros: report.macros_dropped,
        active_sheet: u16::try_from(globals.active)
            .ok()
            .filter(|a| (*a as usize) < metas.len())
            .unwrap_or(0),
        sheets: metas,
        sst,
        fonts: styles.fonts,
        formats: styles.formats,
        xfs: styles.xfs,
        palette: palette.colors,
        externsheets: Vec::new(),
        supbooks: Vec::new(),
        names: Vec::new(),
        drawing_group: Vec::new(),
        theme: None,
    };
    let xlsx = crate::xls::write::package(&book, &sheets, &defined, &[], None)
        .map_err(|e| XlsbError::Corrupt(e.to_string()))?;
    let xlsx = super::notes::into_twin(xlsx, &notes)?;
    super::threads::read_persons(&mut pkg, &mut threads)?;
    let xlsx = super::threads::into_twin(xlsx, &threads)?;
    Ok(Converted { xlsx, report })
}

/// Relationships (id, type, target) by id. The first of an id counts.
fn by_id(rels: &[(String, String, String)]) -> HashMap<&str, &(String, String, String)> {
    let mut out = HashMap::new();
    for r in rels {
        out.entry(r.0.as_str()).or_insert(r);
    }
    out
}

/// The notes (comments part) and hyperlinks of the worksheet `part`; a hyperlink whose
/// target is missing is counted in [`Report::hyperlinks_left`].
fn sheet_notes(
    pkg: &mut Package,
    part: &str,
    data: &[u8],
    report: &mut Report,
) -> Result<super::notes::SheetNotes, XlsbError> {
    let rels = pkg.rels(part)?;
    let targets = super::notes::targets(&rels);
    let mut out = super::notes::SheetNotes::default();
    for rec in Records::new(data) {
        let rec = rec?;
        if rec.rt == rt::HLINK {
            match super::notes::link_of(data.get(rec.body.clone()).unwrap_or_default(), &targets) {
                Some(link) => out.links.push(link),
                None => report.hyperlinks_left += 1,
            }
        }
    }
    if let Some(r) = rels.iter().find(|r| r.1.ends_with("/comments")) {
        if let Some(c) = pkg.part(&r.2, MAX_PART_BYTES)? {
            out.notes = super::notes::read_comments(&c)?;
        }
    }
    Ok(out)
}

/// Where a package keeps its parts, for the save: the workbook part, each sheet's part
/// (`None` for a chart or macro sheet), the shared strings and the styles.
pub(super) struct Parts {
    pub book: Vec<u8>,
    pub sheets: Vec<(String, Option<String>)>,
    pub sst: Option<String>,
    pub styles: Option<String>,
}

pub(super) fn parts(bytes: &[u8]) -> Result<Parts, XlsbError> {
    let mut pkg = Package::open(bytes)?;
    let root = pkg.rels("")?;
    let book_part = root
        .iter()
        .find(|r| r.1.ends_with("/officeDocument"))
        .map(|r| r.2.clone())
        .unwrap_or_else(|| "xl/workbook.bin".to_string());
    let book = pkg
        .part(&book_part, MAX_PART_BYTES)?
        .ok_or(XlsbError::NotXlsb)?;
    let globals = workbook(&book, &mut Report::default())?;
    let rels = pkg.rels(&book_part)?;
    let rel_of = |kind: &str| {
        rels.iter()
            .find(|r| r.1.ends_with(kind))
            .map(|r| r.2.clone())
    };
    let by_id = by_id(&rels);
    let sheets = globals
        .sheets
        .iter()
        .map(|s| {
            let part = s
                .rel
                .as_deref()
                .and_then(|id| by_id.get(id))
                .filter(|r| r.1.ends_with("/worksheet"))
                .map(|r| r.2.clone());
            (s.name.clone(), part)
        })
        .collect();
    Ok(Parts {
        sst: rel_of("/sharedStrings"),
        styles: rel_of("/styles"),
        sheets,
        book,
    })
}

/// The workbook as the formula compiler sees it: sheet names, external sheets and defined
/// names of the workbook part, so a compiled formula uses the part's own indexes.
pub(super) fn formula_book(book_part: &[u8]) -> Result<(Book, Vec<String>), XlsbError> {
    let g = workbook(book_part, &mut Report::default())?;
    let names: Vec<String> = g.sheets.iter().map(|s| s.name.clone()).collect();
    let small = |v: i32| i16::try_from(v).unwrap_or(-1);
    let book = Book {
        date1904: g.date1904,
        macros: false,
        sheets: Vec::new(),
        sst: Vec::new(),
        fonts: Vec::new(),
        formats: Vec::new(),
        xfs: Vec::new(),
        palette: Vec::new(),
        externsheets: g
            .xti
            .iter()
            .map(|&(sup, first, last)| {
                (
                    u16::try_from(sup).unwrap_or(u16::MAX),
                    small(first),
                    small(last),
                )
            })
            .collect(),
        supbooks: g
            .sups
            .iter()
            .map(|s| match s {
                Sup::Own => SupBook::Own,
                Sup::External => SupBook::External,
            })
            .collect(),
        names: g
            .names
            .iter()
            .map(|n| DefinedName {
                name: n.name.clone(),
                sheet: n
                    .local
                    .map_or(0, |s| u16::try_from(s + 1).unwrap_or(u16::MAX)),
                hidden: n.hidden,
                function: n.function,
                rgce: n.rgce.clone(),
            })
            .collect(),
        active_sheet: 0,
        drawing_group: Vec::new(),
        theme: None,
    };
    Ok((book, names))
}

fn count_opaque(data: &[u8]) -> Result<usize, XlsbError> {
    let mut n = 0;
    for rec in Records::new(data) {
        n += usize::from(!known(rec?.rt));
    }
    Ok(n)
}

fn truncated(t: u16) -> XlsbError {
    XlsbError::Corrupt(format!("workbook record 0x{t:04X} is truncated"))
}

fn workbook(data: &[u8], report: &mut Report) -> Result<Globals, XlsbError> {
    let mut g = Globals::default();
    let mut views = 0;
    for rec in Records::new(data) {
        let rec = rec?;
        let mut c = Rd::new(data.get(rec.body.clone()).unwrap_or_default());
        match rec.rt {
            rt::WB_PROP => g.date1904 = c.u32() & 1 != 0,
            rt::BOOK_VIEW => {
                if views == 0 {
                    c.skip(24);
                    g.active = c.u32();
                }
                views += 1;
            }
            rt::BUNDLE_SH => {
                let state = (c.u32() & 3) as u8;
                c.skip(4);
                let rel = c.nullable_wide();
                let name = c.wide();
                g.sheets.push(BundleSheet { name, state, rel });
            }
            rt::SUP_SELF | rt::SUP_SAME => g.sups.push(Sup::Own),
            rt::BEGIN_SUP_BOOK => g.sups.push(Sup::External),
            rt::EXTERN_SHEET => {
                let n = (c.u32() as usize).min(c.remaining() / 12);
                g.xti = (0..n).map(|_| (c.u32(), c.i32(), c.i32())).collect();
            }
            rt::NAME => {
                let flags = c.u32();
                c.skip(1);
                let itab = c.u32();
                let mut name = c.wide();
                let cce = c.u32() as usize;
                let rgce = c.bytes(cce).to_vec();
                let cb = c.u32() as usize;
                let rgcb = c.bytes(cb).to_vec();
                if flags & 0x20 != 0 && !name.starts_with(BUILTIN_PREFIX) {
                    name = format!("{BUILTIN_PREFIX}{name}");
                }
                g.names.push(RawName {
                    name,
                    local: (itab != u32::MAX).then_some(itab),
                    hidden: flags & 1 != 0,
                    function: flags & 0x0A != 0,
                    rgce,
                    rgcb,
                });
            }
            t if !known(t) => report.opaque_records += 1,
            _ => {}
        }
        if c.short {
            return Err(truncated(rec.rt));
        }
    }
    Ok(g)
}

/// The shared string table: text and, for rich strings, (first character, font) runs.
pub(super) fn shared_strings(data: &[u8]) -> Result<Vec<RichText>, XlsbError> {
    let mut out = Vec::new();
    for rec in Records::new(data) {
        let rec = rec?;
        if rec.rt != rt::SST_ITEM {
            continue;
        }
        let mut c = Rd::new(data.get(rec.body.clone()).unwrap_or_default());
        let flags = c.u8();
        let text = c.wide();
        let mut runs = Vec::new();
        if flags & 1 != 0 {
            let n = (c.u32() as usize).min(c.remaining() / 4);
            runs = (0..n).map(|_| (c.u16(), font_index(c.u16()))).collect();
        }
        if c.short {
            return Err(XlsbError::Corrupt("shared string is truncated".into()));
        }
        out.push(RichText { text, runs });
    }
    Ok(out)
}

/// Decodes the defined names. Function and macro names are left out; names whose formula
/// cannot be decoded are left out and reported.
fn defined_names(g: &Globals, refs: &Refs, report: &mut Report) -> Vec<NameOut> {
    let mut out = Vec::new();
    for n in &g.names {
        if n.function || n.rgce.is_empty() {
            continue;
        }
        let ctx = Ctx {
            sheets: refs.sheets,
            names: refs.names,
            xti: refs.xti,
            sups: refs.sups,
            base: (0, 0),
        };
        match ptg12::decode(&n.rgce, &n.rgcb, &ctx) {
            Ok(formula) => out.push(NameOut {
                name: n.name.clone(),
                local_sheet: n.local.filter(|&s| (s as usize) < refs.sheets.len()),
                hidden: n.hidden,
                formula,
            }),
            Err(token) => report.unsupported.push(Unsupported {
                sheet: String::new(),
                cell: format!("name:{}", n.name),
                token,
            }),
        }
    }
    out
}
