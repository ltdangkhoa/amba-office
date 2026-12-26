# Changelog

All notable changes to `amba-office-view` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this crate
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Before 1.0, a minor version
may break the API. The bytes of the links carry a version of their own.

## [Unreleased]

## [0.1.1] - 2026-12-26

### Fixed

- The links of a page with thousands of text boxes took a time that grew with the square of their number. A step
  now looks only at the lines of its own text. The answers are the same.

## [0.1.0] - 2026-12-26

The first version.

### Added

- `TextModel`, the caret model of a laid-out text document. It takes the lines page by page
  (`Page`, `Piece`, `Line`, `CaretPlace`) and says which page it needs next (`NoAnswer::Page`).
- Finding: the place nearest to a point, the character under it, the place of an offset in a
  paragraph, and the caret's bar at a place.
- Steps by character, word, line and view height, and to the ends of a line, of a text and of the
  document. Headers, footers, notes and text boxes are texts of their own (`Story`).
- The word and the paragraph at a place, and the boxes and the text of a range.
- `Line::turn`: places between letters drawn from right to left. Their offsets are exact, their x
  is an estimate, and `Spot::estimated` says so.
- `TextModel::links`: where the arrow keys go from each line of a page and where its words start and
  end, for a viewer that only looks up and follows. `PageLinks::body` and `PageLinks::with_head`
  write them as bytes, `PageLinks::from_bytes` reads them, and `PageLinks::depends_on` names the
  pages whose change makes them stale.
