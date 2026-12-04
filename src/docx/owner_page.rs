//! Page setup from the Word page view's dialog (W3e-A of M122): the owner sets paper size,
//! orientation and margins of one section or of every section with the same core the agent's
//! `set_page` op uses ([`super::page`]: `w:pgSz` and `w:pgMar` only; the gate allows nothing
//! else to differ). One call is one edit; every section it touches is declared in the scope's
//! `page_setup`. [`read_page`] is the dialog's readout of one section.
//!
//! Refused as [`ParaError::Failed`] with nothing changed: a size or margin out of range, a
//! section that does not exist, a text area narrower or lower than 20 mm.

use serde::{Deserialize, Serialize};

use super::page::{read_section, set_page, MarginsMm, PageSize};
use super::para_edit::ParaError;
use super::para_split::done;
use super::{hf, Document};
use crate::edit_docx::DocEdited;

/// Paper size as the dialog sends it: a name, or `{"custom": {"wMm": …, "hMm": …}}`.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(untagged)]
pub enum SizeIn {
    Named(String),
    Custom { custom: CustomMm },
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CustomMm {
    pub w_mm: f64,
    pub h_mm: f64,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq)]
pub struct Margins4 {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

/// Which sections change: `"all"` (the default) or `{"current": n}` (1-based).
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(untagged)]
pub enum SectionIn {
    Word(String),
    Current { current: usize },
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PageSetupIn {
    pub size: Option<SizeIn>,
    pub orientation: Option<String>,
    pub margins_mm: Option<Margins4>,
    pub header_mm: Option<f64>,
    pub footer_mm: Option<f64>,
    pub section: Option<SectionIn>,
}

/// A done page setup edit.
pub struct PageSet {
    pub edited: DocEdited,
    /// Sections changed (1-based).
    pub sections: Vec<usize>,
}

/// The dialog's readout: the page of one section and the section count.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PageReadout {
    pub section: usize,
    pub sections: usize,
    pub page: serde_json::Value,
}

fn fail<T>(m: impl Into<String>) -> Result<T, ParaError> {
    Err(ParaError::Failed(m.into()))
}

/// Applies `setup` to the sections it names; see the module docs.
pub fn set_page_setup(input: &[u8], setup: &PageSetupIn) -> Result<PageSet, ParaError> {
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.content_blocks()?;
    let count = hf::sections(&mut doc)?.len();
    let targets: Vec<usize> = match &setup.section {
        None => (1..=count).collect(),
        Some(SectionIn::Word(w)) if w == "all" => (1..=count).collect(),
        Some(SectionIn::Word(w)) => {
            return fail(format!("'section' must be all or {{current}}, not '{w}'"))
        }
        Some(SectionIn::Current { current }) => vec![*current],
    };
    let size = setup.size.as_ref().map(|s| match s {
        SizeIn::Named(n) => PageSize::Named(n.clone()),
        SizeIn::Custom { custom } => PageSize::Mm {
            w_mm: custom.w_mm,
            h_mm: custom.h_mm,
        },
    });
    let margins =
        (setup.margins_mm.is_some() || setup.header_mm.is_some() || setup.footer_mm.is_some())
            .then(|| {
                let m = setup.margins_mm.unwrap_or_default();
                let has = setup.margins_mm.is_some();
                MarginsMm {
                    top: has.then_some(m.top),
                    right: has.then_some(m.right),
                    bottom: has.then_some(m.bottom),
                    left: has.then_some(m.left),
                    header: setup.header_mm,
                    footer: setup.footer_mm,
                    gutter: None,
                }
            });
    let mut page_setup = std::collections::BTreeSet::new();
    for n in &targets {
        let (origin, _) = set_page(
            &mut doc,
            Some(*n),
            size.as_ref(),
            setup.orientation.as_deref(),
            margins.as_ref(),
        )?;
        if let Some(o) = origin {
            page_setup.insert(o);
        }
    }
    let mut edited = done(
        &mut doc,
        blocks_before,
        format!("set the page of section(s) {targets:?}"),
    )?;
    edited.scope.page_setup = page_setup;
    edited.bytes = doc.save()?;
    Ok(PageSet {
        edited,
        sections: targets,
    })
}

/// The page of section `section` (1-based; default the last) of `input`.
pub fn read_page(input: &[u8], section: Option<usize>) -> Result<PageReadout, ParaError> {
    let mut doc = Document::open(input.to_vec())?;
    let (section, sections, page) = read_section(&mut doc, section)?;
    Ok(PageReadout {
        section,
        sections,
        page,
    })
}
