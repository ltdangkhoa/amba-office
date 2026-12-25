# Synthetic test corpus

Small generated files the unit tests open (`xlsx::test_support::corpus`,
`docx::test_support::fixture`, `pptx::test_support::fixture`). Every file is synthetic: no real
document, customer data or third-party template content beyond what the generating library
ships. Same terms as the crate (MIT OR Apache-2.0).

| File | Made by |
|------|---------|
| `financial_model.xlsx` | rust_xlsxwriter: assumptions, P&L, cash flow and headcount sheets with cross-sheet formulas |
| `sales_ledger.xlsx` | rust_xlsxwriter plus XML post-processing: an Excel table with a calculated column, shared and array formulas, a dynamic array, notes, a pivot cache and pivot table |
| `kpi_charts.xlsx` | rust_xlsxwriter: four charts and two pictures |
| `contract.docx` | hand-written WordprocessingML: a comment, a footnote, a picture, a table, header and footer |
| `report.docx` | python-docx: a short report with headings and a table |
| `deck_template.pptx` | python-pptx from its default template (python-pptx is MIT licensed; the template's core properties name its author) |
| `deck_filled.pptx` | `deck_template.pptx` filled with python-pptx: bullets, a table, a chart with its embedded workbook |

The generators live in the AMBA repository (its Office eval harness); the files are committed
as they are because regenerating stamps new creation times. Tests that need third-party
templates or workbook shapes that cannot travel with the crate read them from that
repository's `tests/office-corpus` and skip when it is absent, unless `AMBA_OFFICE_CORPUS` is set
(see `CONTRIBUTING.md`, "Test files").
