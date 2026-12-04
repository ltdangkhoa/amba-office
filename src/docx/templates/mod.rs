//! Vietnamese document templates (W3e-B): administrative letter (công văn, Nghị định
//! 30/2020/NĐ-CP), service contract, meeting minutes and the financial-statement notes
//! skeleton. Each is built in code as a small `.docx` package (no shipped binaries) with real
//! Word styles (Normal, Heading 1-3, Title, Caption, TOC 1-3), so the format bar and the
//! table of contents update work on the result.
//!
//! ```
//! use amba_office::docx::templates::{build, list, TemplateFields};
//!
//! assert_eq!(list().len(), 4);
//! let bytes = build("cong-van", &TemplateFields::default())?;
//! assert!(bytes.starts_with(b"PK"));
//! # Ok::<(), String>(())
//! ```

mod bctc;
mod bien_ban;
mod cong_van;
mod hop_dong;
mod pack;

#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};

/// What the UI shows for one template.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TemplateInfo {
    pub id: &'static str,
    pub name_vi: &'static str,
    pub name_en: &'static str,
    /// One line, Vietnamese.
    pub description: &'static str,
    /// The same line in English.
    pub description_en: &'static str,
}

/// Optional values the user fills in; an empty one leaves a bracketed placeholder.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TemplateFields {
    pub org_name: Option<String>,
    pub doc_number: Option<String>,
    pub place: Option<String>,
    /// `YYYY-MM-DD` (rendered "ngày d tháng m năm y") or free text, used as typed.
    pub date: Option<String>,
    pub recipient: Option<String>,
    pub subject: Option<String>,
}

const TEMPLATES: [TemplateInfo; 4] = [
    TemplateInfo {
        id: "cong-van",
        name_vi: "Công văn",
        name_en: "Official letter",
        description: "Công văn hành chính theo Nghị định 30/2020/NĐ-CP",
        description_en: "Administrative letter in the Decree 30/2020 layout",
    },
    TemplateInfo {
        id: "hop-dong",
        name_vi: "Hợp đồng dịch vụ",
        name_en: "Service contract",
        description: "Hợp đồng dịch vụ với Bên A, Bên B và các điều khoản chính",
        description_en: "Service contract with two parties and the main clauses",
    },
    TemplateInfo {
        id: "bien-ban",
        name_vi: "Biên bản họp",
        name_en: "Meeting minutes",
        description: "Biên bản họp: thành phần, nội dung, kết luận, chữ ký",
        description_en: "Meeting minutes: attendees, content, conclusions, signatures",
    },
    TemplateInfo {
        id: "thuyet-minh-bctc",
        name_vi: "Thuyết minh báo cáo tài chính",
        name_en: "Financial statement notes",
        description: "Thuyết minh báo cáo tài chính với mục lục và bảng số liệu mẫu",
        description_en: "Financial statement notes with a table of contents and a sample table",
    },
];

/// The available templates.
pub fn list() -> Vec<TemplateInfo> {
    TEMPLATES.to_vec()
}

/// The `.docx` of template `id` with `fields` filled in.
pub fn build(id: &str, fields: &TemplateFields) -> Result<Vec<u8>, String> {
    let f = pack::Fields::new(fields);
    let (title, body) = match id {
        "cong-van" => ("Công văn", cong_van::body(&f)),
        "hop-dong" => ("Hợp đồng dịch vụ", hop_dong::body(&f)),
        "bien-ban" => ("Biên bản họp", bien_ban::body(&f)),
        "thuyet-minh-bctc" => ("Thuyết minh báo cáo tài chính", bctc::body(&f)),
        other => return Err(format!("unknown template: {other}")),
    };
    pack::zip(&body, title)
}
