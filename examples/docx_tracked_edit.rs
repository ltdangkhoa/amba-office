//! Opens a Word document (or creates one from the bundled neutral template), inserts a
//! paragraph as a tracked change, checks the output with the verification gate and saves it.
//!
//! ```text
//! cargo run -p amba-office --example docx_tracked_edit -- [IN.docx] [OUT.docx] [AUTHOR]
//! ```
//!
//! Without `IN.docx` a two-paragraph document is created in memory; without `OUT.docx` the
//! result goes to the system temp directory. The tracked change is written by `AUTHOR`
//! (default [`DEFAULT_AUTHOR`]; `edit_docx_bytes` would write the crate default
//! `gate_docx::REVISION_AUTHOR`). The gate rejects new revisions by any other author.

use std::path::{Path, PathBuf};

use amba_office::docx::ops::parse_ops;
use amba_office::edit_docx::{
    edit_docx_bytes_as, render_docx_from_template, DocTemplate, DocTemplateStart,
};
use amba_office::gate_docx::verify_docx_edit;
use serde_json::json;

/// Author of the tracked change when none is given.
pub const DEFAULT_AUTHOR: &str = "Example Reviewer";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = args.get(1).map(PathBuf::from);
    let author = args.get(2).map_or(DEFAULT_AUTHOR, String::as_str);
    run(args.first().map(PathBuf::from), out, author)?;
    Ok(())
}

/// Runs the example with tracked changes by `author`; returns where the edited document was
/// written.
pub fn run(
    input: Option<PathBuf>,
    out: Option<PathBuf>,
    author: &str,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let original = match &input {
        Some(path) => std::fs::read(path)?,
        None => new_document()?,
    };

    // No target: the new paragraph goes at the end of the body.
    let ops = parse_ops(&json!([
        { "op": "insert_blocks", "blocks": [["Normal", "Added for review: delivery moves to June."]] }
    ]))?;
    // `Some(author)`: tracked changes by that author; `None` would edit untracked.
    let edited = edit_docx_bytes_as(&original, &ops, Some(author), None, false)?;
    edited.applied.iter().for_each(|l| println!("applied: {l}"));

    // With tracked changes the gate also checks that "accept all" gives the untracked edit.
    let report = verify_docx_edit(
        &original,
        &edited.bytes,
        &edited.scope,
        edited.untracked.as_deref(),
    );
    println!(
        "gate ok={}, tracked={}, author {:?}, blocks {} -> {}",
        report.ok,
        edited.scope.tracked,
        edited.scope.revision_author(),
        edited.blocks_before,
        edited.blocks_after
    );
    if !report.ok {
        return Err(report.problems.join("\n").into());
    }
    let out = out.unwrap_or_else(|| std::env::temp_dir().join("amba-office-tracked.docx"));
    std::fs::write(&out, &edited.bytes)?;
    println!("saved {}", out.display());
    Ok(out)
}

/// A new document from the bundled neutral template, checked by the gate.
pub fn new_document() -> Result<Vec<u8>, String> {
    let start = DocTemplateStart {
        template: DocTemplate::Neutral,
        keep_body: false,
    };
    let ops = parse_ops(&json!([
        { "op": "insert_blocks", "blocks": [
            ["Heading1", "Project plan"],
            "Delivery is planned for May."
        ] }
    ]))?;
    render_docx_from_template(&start, Path::new("plan.docx"), &ops, &[])
}
