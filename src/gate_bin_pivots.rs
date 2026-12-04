//! The `.xls` gate's check for pivot tables under a structural save (X2P-P3). A row or
//! column edit moves a pivot's SxView and its cache source (DConRef), and a rename changes
//! the source's sheet name, so the ledger leaves those two records out ([`owns`]) and this
//! module checks them, independently of the save:
//!
//! - the pivots read back from the output equal the original's moved by the scope's steps
//!   with the xlsx path's area rule, and equal the twin's list (`xl/legacyPivots.xml`);
//! - every other byte of each SxView and DConRef is unchanged, in the same order.

use std::collections::BTreeMap;

use crate::verifier::refs::RefEdit;

use crate::gate_bin::BinReport;
use crate::xls::pivots::{self, Listed, Source, DCONREF, SXVIEW};
use crate::xls::{self, Raw};
use crate::xlsx::scope::{EditScope, Step};

/// Records a structural save rewrites and this module checks: SxView on a sheet, DConRef
/// in the globals.
pub(crate) fn owns(id: u16, globals: bool) -> bool {
    if globals {
        id == DCONREF
    } else {
        id == SXVIEW
    }
}

/// The original's pivots after the scope's steps.
fn expected(mut list: Vec<Listed>, scope: &EditScope) -> Vec<Listed> {
    for step in &scope.steps {
        let Step::Edit(edit) = step else { continue };
        match edit {
            RefEdit::Rename { from, to } => {
                for p in &mut list {
                    if &p.sheet == from {
                        p.sheet = to.clone();
                    }
                    if let Source::Range { sheet, .. } = &mut p.source {
                        if sheet == from {
                            *sheet = to.clone();
                        }
                    }
                }
            }
            RefEdit::DeleteSheet { name } => list.retain(|p| &p.sheet != name),
            RefEdit::Insert { sheet, axis, .. } | RefEdit::Delete { sheet, axis, .. } => {
                let mv = |text: &mut String| {
                    if let Some(m) =
                        pivots::parse_area(text).and_then(|a| pivots::moved_area(a, edit, *axis))
                    {
                        *text = pivots::area_text(m[0], m[1], m[2], m[3]);
                    }
                };
                for p in &mut list {
                    if &p.sheet == sheet {
                        mv(&mut p.location);
                    }
                    if let Source::Range { sheet: s, area } = &mut p.source {
                        if s == sheet {
                            mv(area);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    list
}

/// The bytes of a stream's SxView and DConRef records that no edit may change, keyed by
/// the final sheet name (`""` for the globals): positions zeroed, the source path dropped.
fn fixed(
    s: &[u8],
    renames: &dyn Fn(String) -> String,
) -> Result<BTreeMap<String, Vec<Vec<u8>>>, String> {
    let globals = xls::substream(s, 0).map_err(|e| e.to_string())?;
    let mut out: BTreeMap<String, Vec<Vec<u8>>> = BTreeMap::new();
    let keep = |r: &Raw, out: &mut Vec<Vec<u8>>| {
        let mut b = r.body(s).to_vec();
        match r.id {
            SXVIEW => {
                for at in [0, 2, 4, 6, 8, 10, 12] {
                    if let Some(x) = b.get_mut(at..at + 2) {
                        x.fill(0);
                    }
                }
            }
            _ => {
                // DConRef: the range, then the virtual path (checked as the source sheet).
                let cch = b.get(6..8).map_or(0, |x| u16::from_le_bytes([x[0], x[1]])) as usize;
                let wide = b.get(8).is_some_and(|f| f & 1 != 0);
                let end = if cch == 0 {
                    8
                } else {
                    9 + cch * if wide { 2 } else { 1 }
                };
                b = b.get(end..).unwrap_or(&[]).to_vec();
            }
        }
        out.push(b);
    };
    for r in globals.iter().filter(|r| r.id == DCONREF) {
        keep(r, out.entry(String::new()).or_default());
    }
    for b in globals.iter().filter(|r| r.id == 0x0085) {
        let body = b.body(s);
        let at = u32::from_le_bytes(body[..4].try_into().unwrap_or([0; 4])) as usize;
        let name = renames(xls::sheet_name(body).unwrap_or_default());
        let recs = xls::substream(s, at).map_err(|e| e.to_string())?;
        for r in recs.iter().filter(|r| r.depth == 1 && r.id == SXVIEW) {
            keep(r, out.entry(name.clone()).or_default());
        }
    }
    Ok(out)
}

/// Checks the pivots of a structural `.xls` save; `original` and `out` are `Workbook`
/// streams, `edited_xlsx` the twin.
pub(crate) fn check(
    original: &[u8],
    out: &[u8],
    edited_xlsx: &[u8],
    scope: &EditScope,
    r: &mut BinReport,
) {
    let (Ok(before), Ok(got)) = (pivots::read(original), pivots::read(out)) else {
        return r.fail("pivot tables: the records cannot be read");
    };
    if before.is_empty() && got.is_empty() {
        return;
    }
    let want = expected(before, scope);
    if got != want {
        return r.fail(format!(
            "pivot tables: expected {:?}, the file has {:?}",
            short(&want),
            short(&got)
        ));
    }
    let twin = pivots::of_twin(edited_xlsx);
    if twin != got {
        return r.fail(format!(
            "pivot tables: the twin lists {:?}, the file has {:?}",
            short(&twin),
            short(&got)
        ));
    }
    let renames = |mut name: String| {
        for step in &scope.steps {
            if let Step::Edit(RefEdit::Rename { from, to }) = step {
                if &name == from {
                    name = to.clone();
                }
            }
        }
        name
    };
    let deleted: Vec<&str> = scope
        .steps
        .iter()
        .filter_map(|s| match s {
            Step::Edit(RefEdit::DeleteSheet { name }) => Some(name.as_str()),
            _ => None,
        })
        .collect();
    match (fixed(original, &renames), fixed(out, &|n| n)) {
        (Ok(mut a), Ok(b)) => {
            a.retain(|k, _| !deleted.contains(&k.as_str()));
            if a != b {
                r.fail("pivot tables: a pivot record changed beyond its cell positions");
            }
        }
        (Err(e), _) | (_, Err(e)) => r.fail(format!("pivot tables: {e}")),
    }
}

fn short(list: &[Listed]) -> Vec<String> {
    list.iter()
        .map(|p| format!("{}!{} {} <- {:?}", p.sheet, p.location, p.name, p.source))
        .collect()
}
