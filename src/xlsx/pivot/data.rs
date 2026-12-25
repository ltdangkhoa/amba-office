//! Values of a pivot cache: the source block read from the sheet, the cached records, and
//! the shared items Excel indexes them by.

use crate::verifier::xml::El;

use super::super::cells::iso_date_serial;
use super::super::recalc::counts_from_1904;
use super::super::{fmt_num, parse_range, EResult, Workbook, WORKBOOK};
use super::def::Source;

/// One cached value.
#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Blank,
    Num(f64),
    /// A date-time serial in a field the cache keeps as dates.
    Date(f64),
    Text(String),
    Bool(bool),
    Err(String),
}

impl Val {
    /// Identity of an item: Excel matches pivot items case-insensitively.
    pub fn key(&self) -> String {
        match self {
            Val::Blank => "m".into(),
            Val::Num(n) | Val::Date(n) => format!("n{n}"),
            Val::Text(t) => format!("s{}", t.to_lowercase()),
            Val::Bool(b) => format!("b{b}"),
            Val::Err(e) => format!("e{e}"),
        }
    }

    /// Parses a shared item or inline record value (`<s v>`, `<n v>`, `<m/>`, …).
    pub fn from_item(e: &El, days: Calendar) -> Option<Self> {
        let v = e.get("v").unwrap_or("");
        Some(match e.local() {
            "m" => Val::Blank,
            "n" => Val::Num(v.parse().ok()?),
            "s" => Val::Text(v.to_string()),
            "b" => Val::Bool(v == "1" || v == "true"),
            "e" => Val::Err(v.to_string()),
            "d" => Val::Date(days.serial(v)?),
            _ => return None,
        })
    }

    /// The shared item or record element for this value.
    pub fn to_item(&self, days: Calendar) -> El {
        match self {
            Val::Blank => El::new("m"),
            Val::Num(n) => El::new("n").with_attr("v", &fmt_num(*n)),
            Val::Date(n) => El::new("d").with_attr("v", &days.iso(*n)),
            Val::Text(t) => El::new("s").with_attr("v", t),
            Val::Bool(b) => El::new("b").with_attr("v", if *b { "1" } else { "0" }),
            Val::Err(e) => El::new("e").with_attr("v", e),
        }
    }

    pub fn num(&self) -> Option<f64> {
        match self {
            Val::Num(n) | Val::Date(n) => Some(*n),
            _ => None,
        }
    }
}

/// How a workbook counts its days: a pivot cache has the dates as texts, the cells as numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Calendar {
    /// What a number lacks to one of the 1900 system.
    lacks: f64,
}

impl Calendar {
    pub fn new(date1904: bool) -> Self {
        let lacks = match date1904 {
            true => crate::evaluator::DAYS_TO_1904 as f64,
            false => 0.0,
        };
        Self { lacks }
    }

    /// The number of a date such as `2024-03-01T00:00:00`.
    pub fn serial(self, iso: &str) -> Option<f64> {
        iso_date_serial(iso).ok().map(|n| n - self.lacks)
    }

    /// The calendar date and time of a number, to the second.
    pub fn date_time(self, serial: f64) -> chrono::NaiveDateTime {
        let date = chrono::NaiveDate::parse_from_str(&self.iso(serial)[..10], "%Y-%m-%d")
            .unwrap_or_default();
        let secs = ((serial - serial.floor()) * 86_400.0).round() as i64;
        date.and_hms_opt(0, 0, 0).unwrap_or_default() + chrono::Duration::seconds(secs)
    }

    /// `2024-03-01T00:00:00` for a number.
    pub fn iso(self, serial: f64) -> String {
        iso(serial + self.lacks)
    }
}

/// `2024-03-01T00:00:00` for a date serial (1900 system).
fn iso(serial: f64) -> String {
    let day = serial.floor();
    // Serials before 61 count from 1899-12-31 (Excel's phantom 1900-02-29 sits at 60).
    let base = if day < 61.0 {
        (1899, 12, 31)
    } else {
        (1899, 12, 30)
    };
    let date = chrono::NaiveDate::from_ymd_opt(base.0, base.1, base.2)
        .and_then(|b| b.checked_add_signed(chrono::Duration::days(day as i64)))
        .unwrap_or_default();
    let (y, m, d) = (
        chrono::Datelike::year(&date),
        chrono::Datelike::month(&date),
        chrono::Datelike::day(&date),
    );
    let secs = ((serial - day) * 86_400.0).round() as i64;
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}",
        secs / 3600,
        secs / 60 % 60,
        secs % 60
    )
}

/// A record table: one row per source row, one value per cache field.
pub type Table = Vec<Vec<Val>>;

/// Shared items of every cache field (`None` for a field cached inline) and whether it
/// holds dates.
pub fn shared_items(cache: &El, days: Calendar) -> Vec<(Option<Vec<Val>>, bool)> {
    cache
        .child("cacheFields")
        .map(|c| {
            c.els()
                .map(|cf| {
                    let si = cf.child("sharedItems");
                    let items: Vec<Val> = si
                        .map(|s| s.els().filter_map(|e| Val::from_item(e, days)).collect())
                        .unwrap_or_default();
                    let dates = si.is_some_and(|s| s.get("containsDate") == Some("1"))
                        || items.iter().any(|v| matches!(v, Val::Date(_)));
                    ((!items.is_empty()).then_some(items), dates)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The records of a cache, resolved through its shared items.
pub fn read_records(cache: &El, records: &El, days: Calendar) -> EResult<Table> {
    let shared = shared_items(cache, days);
    let mut out = vec![];
    for r in records.els().filter(|e| e.local() == "r") {
        let mut row = vec![];
        for (i, e) in r.els().enumerate() {
            let v = if e.local() == "x" {
                let k: usize = e.get("v").and_then(|v| v.parse().ok()).unwrap_or(0);
                shared
                    .get(i)
                    .and_then(|s| s.0.as_ref())
                    .and_then(|s| s.get(k))
                    .cloned()
                    .ok_or("cache record points past its shared items")?
            } else {
                Val::from_item(e, days).ok_or("unknown cache record value")?
            };
            row.push(v);
        }
        out.push(row);
    }
    Ok(out)
}

impl Workbook {
    /// How this workbook counts its days.
    pub(super) fn calendar(&mut self) -> EResult<Calendar> {
        Ok(Calendar::new(counts_from_1904(self)?))
    }

    /// `(sheet name, A1 range)` a source names, header row included.
    pub(super) fn source_block(&mut self, src: &Source) -> EResult<(String, String)> {
        match src {
            Source::Range { sheet, range } => Ok((sheet.clone(), range.clone())),
            Source::Name(n) => {
                if let Ok((part, table)) = self.find_table(n) {
                    let t = self.doc(&table)?.root.clone();
                    let sheet = self
                        .sheets()?
                        .into_iter()
                        .find(|s| s.part == part)
                        .map(|s| s.name)
                        .ok_or("table sheet")?;
                    let (a, mut b) = parse_range(t.get("ref").unwrap_or(""))?;
                    let totals: u32 = t
                        .get("totalsRowCount")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                    b.row = b.row.saturating_sub(totals).max(a.row);
                    let r = format!(
                        "{}:{}",
                        super::super::cell_name(a.row, a.col),
                        super::super::cell_name(b.row, b.col)
                    );
                    return Ok((sheet, r));
                }
                let wb = self.doc(WORKBOOK)?.root.clone();
                let def = wb
                    .child("definedNames")
                    .and_then(|d| {
                        d.els()
                            .find(|e| e.get("name").is_some_and(|x| x.eq_ignore_ascii_case(n)))
                    })
                    .map(|e| e.text())
                    .ok_or_else(|| format!("pivot source '{n}' not found"))?;
                let (s, r) = def
                    .rsplit_once('!')
                    .ok_or("pivot source name is not a range")?;
                Ok((s.trim_matches('\'').replace("''", "'"), r.replace('$', "")))
            }
        }
    }

    /// The source block of a pivot: header names and one row of values per record.
    /// `dates[i]` marks fields whose numbers the cache keeps as dates.
    pub fn read_source(&mut self, src: &Source, dates: &[bool]) -> EResult<(Vec<String>, Table)> {
        let (sheet, range) = self.source_block(src)?;
        let part = self.sheet_part(&sheet)?;
        let (a, b) = parse_range(&range)?;
        let sst = self.sst_texts()?;
        let root = self.doc(&part)?.root.clone();
        let mut grid =
            vec![vec![Val::Blank; (b.col - a.col + 1) as usize]; (b.row - a.row + 1) as usize];
        if let Some(sd) = root.child("sheetData") {
            for r in sd.els() {
                for c in r.els() {
                    let Some(p) = c.get("r").and_then(crate::verifier::refs::parse_cell) else {
                        continue;
                    };
                    if p.row < a.row || p.row > b.row || p.col < a.col || p.col > b.col {
                        continue;
                    }
                    let i = (p.col - a.col) as usize;
                    let v = match super::super::inspect::cell_value(c, &sst) {
                        serde_json::Value::Null => Val::Blank,
                        serde_json::Value::Bool(x) => Val::Bool(x),
                        serde_json::Value::Number(n) => {
                            let n = n.as_f64().unwrap_or(0.0);
                            if dates.get(i) == Some(&true) {
                                Val::Date(n)
                            } else {
                                Val::Num(n)
                            }
                        }
                        serde_json::Value::String(s) if c.get("t") == Some("e") => Val::Err(s),
                        serde_json::Value::String(s) => Val::Text(s),
                        _ => Val::Blank,
                    };
                    grid[(p.row - a.row) as usize][i] = v;
                }
            }
        }
        let header = grid.remove(0).into_iter().map(|v| match v {
            Val::Text(t) => t,
            Val::Num(n) | Val::Date(n) => fmt_num(n),
            _ => String::new(),
        });
        Ok((header.collect(), grid))
    }

    pub(crate) fn sst_texts(&mut self) -> EResult<Vec<String>> {
        if !self.has_part("xl/sharedStrings.xml") {
            return Ok(vec![]);
        }
        Ok(self
            .doc("xl/sharedStrings.xml")?
            .root
            .els()
            .map(|si| si.find_all("t").iter().map(|t| t.text()).collect())
            .collect())
    }
}
