//! Independent readers of a saved workbook: calamine, and a converter the app names whose
//! output is read again. Each works on a temporary copy, never on the file itself. An `.xlsb` is
//! converted to xlsx, which our reader opens. An `.xlsx` is converted to `.ods`, which calamine
//! reads; there the converter runs under a 3 GB resident-memory cap and a timeout.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use calamine::{Data, Ods, Reader, Xlsb, Xlsx};
use serde::Serialize;

/// What each reader shows of the asked cells (`Sheet!A1` → text).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CellReaders {
    pub calamine: BTreeMap<String, String>,
    pub converted: Option<BTreeMap<String, String>>,
    /// Why the converter did not run (not installed, failed).
    pub converted_skip: Option<String>,
}

/// A folder name no other call uses.
fn scratch(kind: &str) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("amba-qa-{kind}-{}-{n}", std::process::id()))
}

/// `Sheet!B3` → (sheet, zero-based row, zero-based column).
fn split(cell: &str) -> Option<(&str, u32, u32)> {
    let (sheet, at) = cell.rsplit_once('!')?;
    let letters = at.chars().take_while(char::is_ascii_alphabetic).count();
    let col = at[..letters].chars().try_fold(0u32, |n, c| {
        Some(n * 26 + (c.to_ascii_uppercase() as u32 - 'A' as u32 + 1))
    })?;
    let row: u32 = at[letters..].parse().ok()?;
    (col > 0 && row > 0).then_some((sheet, row - 1, col - 1))
}

fn value_text(v: &amba_office::xlsx::read::Value) -> String {
    use amba_office::xlsx::read::Value as V;
    match v {
        V::Number(n) => format!("{n}"),
        V::DateTime(d) => format!("{}", d.serial),
        V::Text(t) => t.to_string(),
        V::Bool(b) => b.to_string(),
        V::Error(e) => e.to_string(),
        V::Empty => String::new(),
    }
}

fn data_text(d: Option<&Data>) -> String {
    match d {
        Some(Data::Float(f)) => format!("{f}"),
        Some(Data::Int(i)) => format!("{i}"),
        Some(Data::String(s)) => s.clone(),
        Some(Data::Bool(b)) => b.to_string(),
        Some(Data::Error(e)) => format!("{e:?}"),
        Some(other) => other.to_string(),
        None => String::new(),
    }
}

/// Reads a saved `.xlsb`. `converter` is the program that makes an xlsx of another copy, or why
/// there is none.
pub fn read_xlsb(
    path: &Path,
    cells: &[String],
    converter: Result<&str, String>,
) -> Result<CellReaders, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let dir = scratch("xlsb");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let copy = dir.join("copy.xlsb");
    std::fs::write(&copy, &bytes).map_err(|e| e.to_string())?;
    let mut book = Xlsb::new(Cursor::new(
        std::fs::read(&copy).map_err(|e| e.to_string())?,
    ))
    .map_err(|e| e.to_string())?;
    let mut calamine = BTreeMap::new();
    for cell in cells {
        let Some((sheet, row, col)) = split(cell) else {
            continue;
        };
        let range = book.worksheet_range(sheet).map_err(|e| e.to_string())?;
        calamine.insert(cell.clone(), data_text(range.get_value((row, col))));
    }
    let (converted, converted_skip) = match converter {
        Err(why) => (None, Some(why)),
        Ok(bin) => {
            let out = dir.join("copy.xlsx");
            match std::process::Command::new(bin)
                .arg(&copy)
                .arg(&out)
                .status()
            {
                Ok(s) if s.success() => {
                    let wb = amba_office::xlsx::read::Workbook::from_bytes(
                        std::fs::read(&out).map_err(|e| e.to_string())?,
                    )
                    .map_err(|e| e.to_string())?;
                    let mut m = BTreeMap::new();
                    for cell in cells {
                        let Some((sheet, row, col)) = split(cell) else {
                            continue;
                        };
                        let s = wb
                            .sheet(sheet, amba_office::xlsx::read::Formulas::Cached)
                            .map_err(|e| e.to_string())?;
                        m.insert(
                            cell.clone(),
                            s.cell(row, col)
                                .map(|c| value_text(&c.value))
                                .unwrap_or_default(),
                        );
                    }
                    (Some(m), None)
                }
                Ok(s) => (None, Some(format!("the converter exited with {s}"))),
                Err(e) => (None, Some(format!("the converter did not start: {e}"))),
            }
        }
    };
    let _ = std::fs::remove_dir_all(&dir);
    Ok(CellReaders {
        calamine,
        converted,
        converted_skip,
    })
}

const CONVERTER_MEM_CAP_KB: u64 = 3 * 1024 * 1024;
const CONVERTER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

/// Runs the converter `from` → `to`, killed above [`CONVERTER_MEM_CAP_KB`] resident or past [`CONVERTER_TIMEOUT`].
fn converter_capped(bin: &str, from: &Path, to: &Path) -> Result<(), String> {
    converter_capped_args(bin, &[from.as_os_str(), to.as_os_str()])
}

/// The same capped run with the converter's raw arguments (a task file, for conversions that need fonts).
pub fn converter_capped_args(bin: &str, args: &[&std::ffi::OsStr]) -> Result<(), String> {
    let mut child = std::process::Command::new(bin)
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("the converter did not start: {e}"))?;
    let start = std::time::Instant::now();
    loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            return if s.success() {
                Ok(())
            } else {
                Err(format!("the converter exited with {s}"))
            };
        }
        let rss = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &child.id().to_string()])
            .output()
            .ok()
            .and_then(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .trim()
                    .parse::<u64>()
                    .ok()
            })
            .unwrap_or(0);
        if rss > CONVERTER_MEM_CAP_KB || start.elapsed() > CONVERTER_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return Err(if rss > CONVERTER_MEM_CAP_KB {
                "the converter went over the memory cap".into()
            } else {
                "the converter timed out".into()
            });
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

fn cells_of<R: Reader<Cursor<Vec<u8>>>>(
    book: &mut R,
    cells: &[String],
) -> Result<BTreeMap<String, String>, String>
where
    R::Error: std::fmt::Display,
{
    let mut m = BTreeMap::new();
    for cell in cells {
        let Some((sheet, row, col)) = split(cell) else {
            continue;
        };
        let range = book.worksheet_range(sheet).map_err(|e| e.to_string())?;
        m.insert(cell.clone(), data_text(range.get_value((row, col))));
    }
    Ok(m)
}

/// Reads a saved `.xlsx`; the converter's copy is an `.ods`. See [`read_xlsb`].
pub fn read_xlsx(
    path: &Path,
    cells: &[String],
    converter: Result<&str, String>,
) -> Result<CellReaders, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut book: Xlsx<_> = Xlsx::new(Cursor::new(bytes.clone())).map_err(|e| e.to_string())?;
    let calamine = cells_of(&mut book, cells)?;
    let (converted, converted_skip) = match converter {
        Err(why) => (None, Some(why)),
        Ok(bin) => {
            let dir = scratch("xlsx");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let (copy, out) = (dir.join("copy.xlsx"), dir.join("copy.ods"));
            std::fs::write(&copy, &bytes).map_err(|e| e.to_string())?;
            let got = converter_capped(bin, &copy, &out).and_then(|()| {
                let ods = std::fs::read(&out).map_err(|e| e.to_string())?;
                let mut book: Ods<_> = Ods::new(Cursor::new(ods)).map_err(|e| e.to_string())?;
                cells_of(&mut book, cells)
            });
            let _ = std::fs::remove_dir_all(&dir);
            match got {
                Ok(m) => (Some(m), None),
                Err(e) => (None, Some(e)),
            }
        }
    };
    Ok(CellReaders {
        calamine,
        converted,
        converted_skip,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn both_types_are_read_without_a_converter_and_say_why() {
        let dir = scratch("readers");
        std::fs::create_dir_all(&dir).unwrap();
        let none = || Err("no converter".to_string());
        let book = dir.join("a.xlsx");
        crate::fixtures::write("bctc-roundtrip-xlsx", &book)
            .unwrap()
            .unwrap();
        let asked = cells(&["CĐKT!C8", "KQKD!B7", "Data!E2", "Data!Z99", "no address"]);
        let r = read_xlsx(&book, &asked, none()).unwrap();
        assert_eq!(r.calamine["CĐKT!C8"], "26250000");
        assert_eq!(r.calamine["KQKD!B7"], "7");
        assert_eq!(r.calamine["Data!E2"], "Bán hàng");
        assert_eq!(r.calamine["Data!Z99"], "");
        assert_eq!(r.calamine.len(), 4);
        assert_eq!(
            (r.converted, r.converted_skip.as_deref()),
            (None, Some("no converter"))
        );
        assert!(read_xlsx(&book, &cells(&["None!A1"]), none()).is_err());

        let binary = dir.join("a.xlsb");
        crate::fixtures::write("xlsb-sample", &binary)
            .unwrap()
            .unwrap();
        let r = read_xlsb(&binary, &[], none()).unwrap();
        assert_eq!(r.converted_skip.as_deref(), Some("no converter"));
        // A program that fails is said so, and changes nothing.
        let r = read_xlsx(&book, &asked, Ok("/usr/bin/false")).unwrap();
        assert!(r.converted.is_none() && r.converted_skip.unwrap().contains("exited"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
