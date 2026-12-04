//! Semantic OOXML verification: the checks behind the edit gates.
//!
//! Compares an original package with an edited one and reports, per task:
//! whether the requested change was made, whether anything *outside* the requested scope
//! changed (part level: byte-identical / canonical XML; semantic level: cell values,
//! formulas, effective styles, CF/DV, charts + series refs, drawings/anchors, tables,
//! comments, pivots, defined names; docx blocks/styles/numbering/comments; pptx slides,
//! layouts, masters, themes) and whether the package is still valid (well-formed XML in
//! every part, content types, relationships, independent reader).

pub mod checks;
pub mod integrity;
pub mod layout;
pub mod model_chart;
pub mod model_doc;
pub mod model_xlsx;
pub mod package;
pub mod refs;
pub mod revisions;
pub mod task;
pub mod wellformed;
pub mod xml;

pub use task::{status_score, verify_task, TaskResult};
