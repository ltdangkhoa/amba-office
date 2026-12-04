//! Locations: a place inside an office document, the same shape for every format.
//!
//! A viewer that lets someone point at part of a document (select cells, click a paragraph,
//! pick a shape on a slide) needs to say *where* in a form that outlives the pixels: the host
//! application may store it, show it, send it elsewhere, or later ask a viewer to go back to
//! it. [`Location`] is that form. It describes the document's own structure, not the screen:
//!
//! | Variant | Formats | Meaning |
//! |---|---|---|
//! | [`Location::Cells`] | xlsx | a sheet (by tab name) and an A1 cell or range |
//! | [`Location::Page`] | docx, PDF output | a page, 0-based |
//! | [`Location::TextSpan`] | docx, pptx text | characters `start..end` of a paragraph, 0-based |
//! | [`Location::Slide`] | pptx | a slide, 0-based, optionally one shape on it by id |
//!
//! Indexes are 0-based like the rest of the crate; only A1 cell references are 1-based,
//! because that is how they are written. Text offsets count Unicode scalar values (`char`s),
//! so they do not depend on the encoding a host uses.
//!
//! Where locations come from:
//!
//! * Grids: [`crate::xlsx::view::SheetLayout::cell_at`] (and [`crate::xlsx::view::SheetGrid`])
//!   hit-test a point of a canvas grid to a cell, and [`Location::cells`] wraps a range.
//! * Pages and slides: a [`crate::display::DisplayList`] can carry hit regions tagged with a
//!   location ([`crate::display::DisplayListBuilder::region`]), and
//!   [`crate::display::DisplayList::hit`] finds the one under a point.
//!
//! What a host does with a location (links, comments, sharing) is up to the host; this module
//! knows nothing about it.
//!
//! # Example
//!
//! ```
//! use amba_office::location::Location;
//! use amba_office::xlsx::view::CellRange;
//!
//! let range = CellRange { first_row: 11, first_col: 1, last_row: 19, last_col: 3 };
//! let place = Location::cells("Bảng 1", range);
//! assert_eq!(place, Location::Cells { sheet: "Bảng 1".into(), range: "B12:D20".into() });
//! assert_eq!(place.cell_range(), Some(range));
//!
//! // Serialised with a `kind` tag, field names in camelCase.
//! let json = serde_json::to_string(&Location::Slide { index: 2, shape: Some("7".into()) })?;
//! assert_eq!(json, r#"{"kind":"slide","index":2,"shape":"7"}"#);
//! # Ok::<(), serde_json::Error>(())
//! ```

#![warn(missing_docs)]

use serde::{Deserialize, Serialize};

use crate::xlsx::view::CellRange;

/// A place inside a document. See the [module docs](self) for the meaning of each variant.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Location {
    /// Cells of a worksheet.
    Cells {
        /// The sheet's tab name, as in the workbook.
        sheet: String,
        /// An A1 cell (`B12`) or range (`B12:D20`), top-left first.
        range: String,
    },
    /// A page, 0-based.
    Page {
        /// Page index, 0-based.
        index: u32,
    },
    /// Characters `start..end` (end exclusive) of a paragraph.
    TextSpan {
        /// Paragraph index in document order, 0-based.
        paragraph: u32,
        /// First character, in Unicode scalar values from the paragraph start.
        start: u32,
        /// One past the last character.
        end: u32,
    },
    /// A slide, optionally one shape on it.
    Slide {
        /// Slide index in presentation order, 0-based.
        index: u32,
        /// The shape's id on the slide (`p:cNvPr/@id`), when the place is one shape.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shape: Option<String>,
    },
}

impl Location {
    /// Cells of `sheet`, the range written in A1 form (`B12`, or `B12:D20` top-left first).
    pub fn cells(sheet: impl Into<String>, range: CellRange) -> Location {
        Location::Cells {
            sheet: sheet.into(),
            range: range.to_a1(),
        }
    }

    /// One cell of `sheet`, 0-based row and column.
    pub fn cell(sheet: impl Into<String>, row: u32, col: u32) -> Location {
        Location::cells(
            sheet,
            CellRange {
                first_row: row,
                first_col: col,
                last_row: row,
                last_col: col,
            },
        )
    }

    /// The cell range of a [`Location::Cells`], normalised top-left first; `None` for other
    /// variants or a range that is not valid A1.
    pub fn cell_range(&self) -> Option<CellRange> {
        match self {
            Location::Cells { range, .. } => CellRange::parse(range),
            _ => None,
        }
    }

    /// The sheet name of a [`Location::Cells`].
    pub fn sheet(&self) -> Option<&str> {
        match self {
            Location::Cells { sheet, .. } => Some(sheet),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_are_normalised_and_round_trip_through_json() {
        let backwards = CellRange::parse("D20:B12").unwrap();
        let place = Location::cells("KQKD", backwards);
        assert_eq!(
            place,
            Location::Cells {
                sheet: "KQKD".into(),
                range: "B12:D20".into()
            }
        );
        assert_eq!(place.sheet(), Some("KQKD"));
        assert_eq!(
            Location::cell("S", 0, 27),
            Location::Cells {
                sheet: "S".into(),
                range: "AB1".into()
            }
        );

        for loc in [
            place,
            Location::Page { index: 0 },
            Location::TextSpan {
                paragraph: 3,
                start: 5,
                end: 12,
            },
            Location::Slide {
                index: 1,
                shape: None,
            },
            Location::Slide {
                index: 1,
                shape: Some("42".into()),
            },
        ] {
            let json = serde_json::to_string(&loc).unwrap();
            assert_eq!(
                serde_json::from_str::<Location>(&json).unwrap(),
                loc,
                "{json}"
            );
        }
        let span = serde_json::to_value(Location::TextSpan {
            paragraph: 3,
            start: 5,
            end: 12,
        })
        .unwrap();
        assert_eq!(
            span,
            serde_json::json!({ "kind": "textSpan", "paragraph": 3, "start": 5, "end": 12 })
        );
    }

    #[test]
    fn cell_range_only_for_valid_cells() {
        assert_eq!(Location::Page { index: 1 }.cell_range(), None);
        assert_eq!(
            Location::Cells {
                sheet: "S".into(),
                range: "not a range".into()
            }
            .cell_range(),
            None
        );
        assert_eq!(
            Location::Cells {
                sheet: "S".into(),
                range: "C3".into()
            }
            .cell_range(),
            Some(CellRange {
                first_row: 2,
                first_col: 2,
                last_row: 2,
                last_col: 2
            })
        );
    }
}
