//! Which cells of a sheet hold something else than in the file, without a second tree of the sheet: each
//! cell of the tree is written and compared with its bytes in the file.

use std::collections::HashSet;

use super::super::cell_scan::{attr, row_cells, scan_rows, CellLoc, RowLoc};
use super::super::size_patch::find;
use crate::verifier::refs;
use crate::verifier::xml::{self, El};

type Cell = (u32, u32);

/// The cells of `now` with another content than in `file`, the bytes of the same part; `None` when this
/// way does not tell: a row was hidden or shown, a shared formula was changed, or the part is written in
/// another way than expected.
pub(super) fn changed_cells(file: &[u8], now: &El) -> Option<HashSet<Cell>> {
    // A comment or a CDATA section may hold what looks like a cell.
    if now.name.contains(':') || find(file, b"<!", 0).is_some() {
        return None;
    }
    let before = scan_rows(file)?;
    let mut old = before.rows.iter().peekable();
    let mut look = Look {
        file,
        text: String::new(),
        out: HashSet::new(),
    };
    let mut last = 0;
    for row in now.child("sheetData")?.els() {
        let r: u32 = row.get("r")?.parse().ok()?;
        if row.local() != "row" || r <= last {
            return None;
        }
        last = r;
        while let Some(gone) = old.next_if(|o| o.r < r) {
            look.row(Some(gone), None)?;
        }
        look.row(old.next_if(|o| o.r == r), Some(row))?;
    }
    for gone in old {
        look.row(Some(gone), None)?;
    }
    Some(look.out)
}

struct Look<'a> {
    file: &'a [u8],
    /// The cell as it is written now.
    text: String,
    out: HashSet<Cell>,
}

impl Look<'_> {
    fn row(&mut self, old: Option<&RowLoc>, new: Option<&El>) -> Option<()> {
        let hides = |v: Option<&[u8]>| matches!(v, Some(b"1" | b"true"));
        let tag = old.and_then(|o| attr(&self.file[o.start..o.open_end], b"hidden"));
        let hidden = new.and_then(|r| r.get("hidden")).map(str::as_bytes);
        if hides(tag) != hides(hidden) {
            return None;
        }
        let cells = match old {
            Some(row) => row_cells(self.file, row)?,
            None => vec![],
        };
        if !cells.windows(2).all(|w| w[0].col < w[1].col) {
            return None;
        }
        let mut cells = cells.iter().peekable();
        let mut last = None;
        for c in new.into_iter().flat_map(El::els) {
            let at = refs::parse_cell(c.get("r")?)?;
            if c.local() != "c" || last.is_some_and(|l| l >= at.col) {
                return None;
            }
            last = Some(at.col);
            while let Some(gone) = cells.next_if(|o| o.col < at.col) {
                self.cell(Some(gone), None, (gone.row, gone.col))?;
            }
            self.cell(
                cells.next_if(|o| o.col == at.col),
                Some(c),
                (at.row, at.col),
            )?;
        }
        for gone in cells {
            self.cell(Some(gone), None, (gone.row, gone.col))?;
        }
        Some(())
    }

    fn cell(&mut self, old: Option<&CellLoc>, new: Option<&El>, at: Cell) -> Option<()> {
        let old = old.map(|o| &self.file[o.start..o.end]);
        if let (Some(old), Some(new)) = (old, new) {
            self.text.clear();
            xml::write_el(new, &mut self.text);
            if self.text.as_bytes() == old {
                return Some(());
            }
        }
        let old = match old {
            Some(raw) => Some(xml::parse(raw).ok()?.root),
            None => None,
        };
        let (a, b) = (old.as_ref().and_then(content), new.and_then(content));
        if a == b {
            return Some(());
        }
        // Others may take their formula from this one.
        let shared = |c: Option<&El>| {
            let f = c.and_then(|c| c.child("f"));
            f.is_some_and(|f| f.get("t") == Some("shared"))
        };
        if shared(old.as_ref()) || shared(new) {
            return None;
        }
        self.out.insert(at);
        Some(())
    }
}

/// What a formula can read of the cell, and its own formula: all but its look. `None`: nothing.
fn content(c: &El) -> Option<Vec<String>> {
    let mut out = vec![];
    for part in c.els().filter(|e| matches!(e.local(), "f" | "v" | "is")) {
        let mut text = String::new();
        xml::write_el(part, &mut text);
        out.push(text);
    }
    if out.is_empty() {
        return None;
    }
    let attrs = ["t", "cm", "vm"].map(|k| c.get(k).unwrap_or_default().to_string());
    out.extend(attrs);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(rows: &str) -> String {
        format!("<worksheet xmlns=\"m\"><sheetData>{rows}</sheetData></worksheet>")
    }

    fn found(file: &str, now: &str) -> Option<Vec<Cell>> {
        let now = xml::parse(sheet(now).as_bytes()).unwrap();
        let cells = changed_cells(sheet(file).as_bytes(), &now.root)?;
        let mut cells: Vec<Cell> = cells.into_iter().collect();
        cells.sort_unstable();
        Some(cells)
    }

    const FILE: &str =
        "<row r=\"1\"><c r=\"A1\" s=\"1\"><v>1</v></c><c r=\"C1\"><f>A1&gt;0</f><v>2</v></c></row>\
        <row r=\"3\" hidden=\"1\"><c r=\"B3\" t=\"s\"><v>0</v></c></row>";

    #[test]
    fn the_same_sheet_has_no_changed_cell() {
        assert_eq!(found(FILE, FILE), Some(vec![]));
        // Written in another way, or with another look.
        let other = FILE.replace("<c r=\"A1\" s=\"1\">", "<c s=\"4\"  r='A1'>");
        assert_eq!(found(&other, FILE), Some(vec![]));
        assert_eq!(found(FILE, &other), Some(vec![]));
        // A cell with a look alone holds nothing.
        let styled = FILE.replace("<c r=\"C1\">", "<c r=\"B1\" s=\"3\"/><c r=\"C1\">");
        assert_eq!(found(FILE, &styled), Some(vec![]));
        assert_eq!(found(&styled, FILE), Some(vec![]));
    }

    #[test]
    fn each_changed_added_and_removed_cell_is_found() {
        for (from, to, at) in [
            ("<v>1</v>", "<v>3</v>", (0, 0)),
            ("<f>A1&gt;0</f>", "<f>A1&gt;1</f>", (0, 2)),
            ("<f>A1&gt;0</f>", "", (0, 2)),
            ("<v>2</v>", "", (0, 2)),
            ("t=\"s\"", "t=\"str\"", (2, 1)),
            ("<c r=\"B3\" t=\"s\"><v>0</v></c>", "", (2, 1)),
            (
                "<row r=\"3\"",
                "<row r=\"2\"><c r=\"D2\"><v>1</v></c></row><row r=\"3\"",
                (1, 3),
            ),
        ] {
            let other = FILE.replacen(from, to, 1);
            assert_ne!(other, FILE);
            assert_eq!(found(FILE, &other), Some(vec![at]), "{to}");
            assert_eq!(found(&other, FILE), Some(vec![at]), "{to}");
        }
    }

    #[test]
    fn what_this_way_does_not_tell_is_said() {
        assert_eq!(found(FILE, &FILE.replace(" hidden=\"1\"", "")), None);
        let shared =
            "<row r=\"1\"><c r=\"A1\"><f t=\"shared\" ref=\"A1:A2\" si=\"0\">B1</f></c></row>";
        assert_eq!(found(shared, shared), Some(vec![]));
        assert_eq!(found(shared, &shared.replace("B1<", "B2<")), None);
        assert_eq!(found(&format!("<!-- x -->{FILE}"), FILE), None);
        assert_eq!(found("<row r=\"2\"/><row r=\"1\"/>", FILE), None);
    }
}
