//! Empty cells in the worksheet parse (epic X5): a fast read of runs of `<c r=".." s=".."/>`
//! straight from the stream, and which empty cells stretch [`ViewSheet::shown_range`].

use std::io::BufRead;

#[cfg(doc)]
use super::ViewSheet;
use super::{parse_cell_ref, Cell, CellRange, ColSpan, Parser, Raw, NO_FORMULA};

/// The run of empty cells being read, for the shown range: one row, consecutive columns,
/// one style, and the row's own style (`<row s customFormat>`) when it has one.
#[derive(Clone, Copy)]
pub(super) struct Pending {
    row: u32,
    first: u32,
    last: u32,
    style: u32,
    row_style: Option<u32>,
}

/// The columns `first..=last` of a run of empty cells of `style` that add something to what
/// the row shows: those whose style differs from the style the place has without a cell
/// (`row_style` when the row has one, else the `<col style>` of the column, else 0). The
/// first and the last such column, or `None`.
pub(super) fn visible_blanks(
    cols: &[ColSpan],
    row_style: Option<u32>,
    first: u32,
    last: u32,
    style: u32,
) -> Option<(u32, u32)> {
    if let Some(rs) = row_style {
        return (rs != style).then_some((first, last));
    }
    // The default style at `c`, and the columns around `c` that share it (inclusive).
    let default_at = |c: u32| -> (u32, u32, u32) {
        let i = cols.partition_point(|s| s.max < c);
        match cols.get(i) {
            Some(s) if s.min <= c => (s.style.unwrap_or(0), s.min, s.max),
            next => (
                0,
                i.checked_sub(1)
                    .map_or(0, |j| cols[j].max.saturating_add(1)),
                next.map_or(u32::MAX, |s| s.min.saturating_sub(1)),
            ),
        }
    };
    let mut lo = first;
    loop {
        let (st, _, hi) = default_at(lo);
        if st != style {
            break;
        }
        let hi = hi.max(lo);
        if hi >= last {
            return None;
        }
        lo = hi + 1;
    }
    let mut hi = last;
    loop {
        let (st, l, _) = default_at(hi);
        if st != style {
            break;
        }
        let l = l.min(hi);
        if l <= lo {
            return None;
        }
        hi = l - 1;
    }
    Some((lo, hi))
}

/// The bytes an empty `<c/>` takes, its place (`r`) and its style (`s`).
type EmptyCell = (usize, Option<(u32, u32)>, u32);

/// `<c` attributes `/>` at the start of `tag`: the bytes it takes, its place (`r`) and its
/// style (`s`), read as the event parse reads them. `None` when `tag` is anything else, is
/// cut off by the end of `tag`, or has an attribute the fast read does not take on (an
/// entity, a stray quote): the event parse reads it then.
fn empty_cell(tag: &[u8]) -> Option<EmptyCell> {
    let rest = tag.strip_prefix(b"<c")?;
    if !rest.first()?.is_ascii_whitespace() {
        return None;
    }
    let gt = rest.iter().position(|&b| b == b'>')?;
    let inner = rest[..gt].strip_suffix(b"/")?;
    let mut pos = None;
    let mut style = 0;
    let mut i = 0;
    let skip_ws = |i: &mut usize| {
        while inner.get(*i).is_some_and(u8::is_ascii_whitespace) {
            *i += 1;
        }
    };
    loop {
        skip_ws(&mut i);
        if i == inner.len() {
            break;
        }
        let end = i + inner[i..]
            .iter()
            .position(|&b| b == b'=' || b.is_ascii_whitespace())?;
        let name = &inner[i..end];
        i = end;
        skip_ws(&mut i);
        if inner.get(i) != Some(&b'=') {
            return None;
        }
        i += 1;
        skip_ws(&mut i);
        let q = *inner.get(i)?;
        if q != b'"' && q != b'\'' {
            return None;
        }
        let start = i + 1;
        let len = inner[start..].iter().position(|&b| b == q)?;
        let v = &inner[start..start + len];
        if v.iter().any(|&b| matches!(b, b'&' | b'<' | b'"' | b'\'')) {
            return None;
        }
        match name {
            b"r" => pos = parse_cell_ref(v),
            b"s" => {
                style = std::str::from_utf8(v)
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0)
            }
            _ => {}
        }
        i = start + len + 1;
    }
    Some((2 + gt + 1, pos, style))
}

impl<R: BufRead> Parser<R> {
    /// Reads the empty `<c .../>` elements that follow, straight from the stream rather
    /// than through XML events, until anything else (left to the event parse). The reader
    /// sits between tags here, so it resumes cleanly; whitespace between tags is dropped
    /// (the parse ignores text inside a row).
    pub(super) fn fast_blanks(
        &mut self,
        row: &mut u32,
        next_col: &mut u32,
        in_row: bool,
    ) -> Result<(), String> {
        loop {
            let src = self.reader.get_mut();
            let buf = src.fill_buf().map_err(|e| e.to_string())?;
            let ws = buf.iter().take_while(|b| b.is_ascii_whitespace()).count();
            if ws == buf.len() {
                if ws == 0 {
                    return Ok(());
                }
                src.consume(ws);
                continue;
            }
            let Some((len, pos, style)) = empty_cell(&buf[ws..]) else {
                src.consume(ws);
                return Ok(());
            };
            src.consume(ws + len);
            let (r, c) = pos.unwrap_or((*row, *next_col));
            if !in_row {
                *row = r;
            }
            *next_col = c + 1;
            CellRange::grow(&mut self.sheet.used, r, c);
            self.note_blank(r, c, style);
            self.sheet.cells.push(Cell {
                row: r,
                col: c,
                style,
                formula: NO_FORMULA,
                value: Raw::Empty,
            });
        }
    }

    /// Counts an empty cell without a formula towards the shown range.
    pub(super) fn note_blank(&mut self, row: u32, col: u32, style: u32) {
        if let Some(p) = self.blank.as_mut() {
            if p.row == row && p.style == style && p.last.checked_add(1) == Some(col) {
                p.last = col;
                return;
            }
        }
        self.flush_blank();
        let row_style = self
            .sheet
            .rows
            .last()
            .filter(|m| m.0 == row)
            .and_then(|m| m.1.style);
        self.blank = Some(Pending {
            row,
            first: col,
            last: col,
            style,
            row_style,
        });
    }

    /// Adds the run being read to the bounding box of its style.
    pub(super) fn flush_blank(&mut self) {
        let Some(p) = self.blank.take() else {
            return;
        };
        let Some((a, b)) = visible_blanks(&self.sheet.cols, p.row_style, p.first, p.last, p.style)
        else {
            return;
        };
        if let Some(styled) = self.sheet.styled_empty.as_mut() {
            let r = styled.entry(p.style).or_insert(CellRange {
                first_row: p.row,
                first_col: a,
                last_row: p.row,
                last_col: b,
            });
            r.first_row = r.first_row.min(p.row);
            r.first_col = r.first_col.min(a);
            r.last_row = r.last_row.max(p.row);
            r.last_col = r.last_col.max(b);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(min: u32, max: u32, style: Option<u32>) -> ColSpan {
        ColSpan {
            min,
            max,
            width: None,
            custom_width: false,
            hidden: false,
            style,
        }
    }

    #[test]
    fn empty_cells_are_read_like_the_event_parse() {
        assert_eq!(
            empty_cell(br#"<c r="XEY12" s="5"/><c"#),
            Some((20, Some((11, 16378)), 5))
        );
        assert_eq!(
            empty_cell(b"<c s='7' r='B2' />"),
            Some((18, Some((1, 1)), 7))
        );
        assert_eq!(
            empty_cell(br#"<c r="A1" s="x"/>"#),
            Some((17, Some((0, 0)), 0))
        );
        assert_eq!(
            empty_cell(br#"<c r="A1" t="s" cm="1"/>"#).map(|t| t.2),
            Some(0)
        );
        // Left to the event parse.
        for t in [
            &br#"<c r="A1"><v>1</v></c>"#[..],
            br#"<c r="A1" s="1""#,
            br#"<col min="1"/>"#,
            br#"<x:c r="A1"/>"#,
            br#"<c r="A&amp;1"/>"#,
            br#"<c r=A1/>"#,
            br#"<c/>"#,
        ] {
            assert_eq!(empty_cell(t), None, "{}", String::from_utf8_lossy(t));
        }
    }

    #[test]
    fn blanks_like_their_row_or_column_add_nothing() {
        let cols = [
            span(23, 38, Some(5)),
            span(39, 39, Some(6)),
            span(40, 16_378, Some(5)),
        ];
        // Equal to the column default except column 39.
        assert_eq!(visible_blanks(&cols, None, 23, 16_378, 5), Some((39, 39)));
        assert_eq!(visible_blanks(&cols, None, 40, 16_378, 5), None);
        // No column style: the default is 0.
        assert_eq!(visible_blanks(&cols, None, 0, 30, 5), Some((0, 22)));
        assert_eq!(visible_blanks(&cols, None, 0, 30, 0), Some((23, 30)));
        assert_eq!(visible_blanks(&[], None, 5, 9, 0), None);
        assert_eq!(visible_blanks(&[], None, 5, 9, 3), Some((5, 9)));
        // The row's style wins over the columns'.
        assert_eq!(visible_blanks(&cols, Some(7), 23, 16_378, 7), None);
        assert_eq!(
            visible_blanks(&cols, Some(7), 23, 16_378, 5),
            Some((23, 16_378))
        );
        // Overlapping spans still end.
        let odd = [
            span(0, 10, Some(2)),
            span(5, 3, Some(2)),
            span(4, 20, Some(1)),
        ];
        let _ = visible_blanks(&odd, None, 0, 30, 2);
    }
}
