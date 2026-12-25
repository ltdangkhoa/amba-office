//! The cells of a table row beyond the header's columns. The Markdown parser follows the GitHub
//! rule and leaves them out; a figure that is gone from a table is worse than a column without
//! a heading, so they are read from the source.

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use super::emphasis::Signs;

/// Most columns a table grows to, Word's own limit. What a row has beyond them stands together
/// in the last one.
const MAX_COLS: usize = 63;

/// Most empty cells written to square up a table (the parser has the same limit). Beyond it the
/// short rows stay short, so that one long row does not blow up a table of many short ones.
pub(super) const MAX_FILLED: usize = 1 << 18;

/// The Markdown of the cells in `rest`, what follows the last cell the parser gave of a row with
/// `have` cells. A bar inside a cell is escaped.
pub(super) fn extra_cells(rest: &str, have: usize) -> Vec<String> {
    let rest = rest.trim();
    let rest = rest.strip_prefix('|').unwrap_or(rest);
    if rest.is_empty() {
        return Vec::new();
    }
    let mut cells = vec![String::new()];
    let (mut escaped, mut chars) = (false, rest.chars().peekable());
    while let Some(c) = chars.next() {
        if c == '|' && !escaped {
            // The last bar closes the row.
            if chars.peek().is_some() {
                cells.push(String::new());
            }
        } else if let Some(cell) = cells.last_mut() {
            cell.push(c);
        }
        escaped = c == '\\';
    }
    for cell in &mut cells {
        *cell = cell.trim().to_string();
    }
    let room = MAX_COLS.saturating_sub(have).max(1);
    if cells.len() > room {
        let last = cells.split_off(room - 1).join(" \\| ");
        cells.push(last);
    }
    cells
}

/// The events of one cell, its start and end included. The cell is read as the header of a table
/// of its own: `- 5` or `# 1` in it is text, as in every other cell. One that is not read so
/// (an empty one, for example) is its plain text: the cells behind it must not move.
pub(super) fn cell_events(cell: &str, options: Options) -> Vec<Event<'static>> {
    let source = format!("| {cell} |\n|-|\n");
    let mut inner = Vec::new();
    let mut open = false;
    let mut signs = Signs::default();
    for (event, range) in Parser::new_ext(&source, options).into_offset_iter() {
        match signs.read(&source, event, &range) {
            Event::Start(Tag::TableCell) => open = true,
            Event::End(TagEnd::TableCell) => break,
            event if open => inner.push(event.into_static()),
            _ => {}
        }
    }
    if inner.is_empty() && !cell.is_empty() {
        inner.push(Event::Text(cell.to_string().into()));
    }
    inner.insert(0, Event::Start(Tag::TableCell));
    inner.push(Event::End(TagEnd::TableCell));
    inner
}
