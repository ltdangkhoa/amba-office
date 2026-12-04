//! Writes the text calibration corpus (TASK-770, roadmap S1) into a directory: synthetic
//! paragraphs in Calibri, Cambria, Arial, Times New Roman and Courier New (laid out with the
//! bundled Carlito, Caladea and Liberation Sans, Serif and Mono, TASK-772) at several
//! sizes and widths, English and Vietnamese, left-aligned and justified. Per case it writes a
//! tiny docx (one paragraph per page, the page's text width equal to the layout width) and
//! `manifest.json` with the lines `amba_office::text` produced for the same paragraphs.
//!
//! ```text
//! cargo run -p amba-office --example text_calibration -- OUT_DIR
//! ```
//!
//! Driven by `pnpm run fidelity:text` (`scripts/office-fidelity/text-calibration.mjs`), which
//! converts each docx to PDF with ONLYOFFICE's `x2t` and compares the line breaks and widths.

use std::io::Write;
use std::path::PathBuf;

use amba_office::text::{
    layout_paragraph, Align, FontLibrary, LineSpacing, Paragraph, ParagraphProps, RunStyle,
};
use serde_json::json;

const EN: &str = "The quarterly report summarises revenue, operating costs and cash flow for every business unit. Figures are stated in thousands unless noted otherwise, and comparative amounts for the previous year have been restated where accounting policies changed during the period under review.";
const VI: &str = "Báo cáo tài chính hợp nhất cho năm tài chính kết thúc ngày 31 tháng 12 năm 2025 được lập theo Chuẩn mực kế toán Việt Nam, Chế độ kế toán doanh nghiệp Việt Nam và các quy định pháp lý có liên quan đến việc lập và trình bày báo cáo tài chính hợp nhất của Tập đoàn.";

const FAMILIES: [&str; 5] = [
    "Calibri",
    "Cambria",
    "Arial",
    "Times New Roman",
    "Courier New",
];
const SIZES: [f32; 3] = [9.0, 11.0, 14.0];
/// Text widths in points (the docx page width minus 1-inch margins on both sides).
const WIDTHS: [f32; 3] = [150.0, 260.0, 420.0];
const MARGIN_TWIPS: u32 = 1440;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// A docx with one paragraph per page, Word's defaults otherwise (no kerning, no spacing).
fn docx(paragraphs: &[(String, &str, f32, Align, &str)], width_pt: f32) -> Vec<u8> {
    let page_w = (width_pt * 20.0).round() as u32 + 2 * MARGIN_TWIPS;
    let mut body = String::new();
    for (i, (text, family, size, align, lang)) in paragraphs.iter().enumerate() {
        let jc = if *align == Align::Justify {
            "both"
        } else {
            "left"
        };
        let brk = if i > 0 { "<w:pageBreakBefore/>" } else { "" };
        let half_pt = (size * 2.0).round() as u32;
        body.push_str(&format!(
            r#"<w:p><w:pPr>{brk}<w:spacing w:before="0" w:after="0" w:line="240" w:lineRule="auto"/><w:ind w:left="0" w:right="0"/><w:jc w:val="{jc}"/></w:pPr><w:r><w:rPr><w:rFonts w:ascii="{family}" w:hAnsi="{family}" w:cs="{family}" w:eastAsia="{family}"/><w:sz w:val="{half_pt}"/><w:szCs w:val="{half_pt}"/><w:lang w:val="{lang}"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
            esc(text)
        ));
    }
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}<w:sectPr><w:pgSz w:w="{page_w}" w:h="16838"/><w:pgMar w:top="1440" w:right="{MARGIN_TWIPS}" w:bottom="1440" w:left="{MARGIN_TWIPS}" w:header="0" w:footer="0" w:gutter="0"/></w:sectPr></w:body></w:document>"#
    );
    let parts = [
        ("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#.to_string()),
        ("_rels/.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#.to_string()),
        ("word/document.xml", document),
    ];
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut buf);
    let opt = zip::write::SimpleFileOptions::default();
    for (name, xml) in parts {
        z.start_file(name, opt).expect("zip entry");
        z.write_all(xml.as_bytes()).expect("zip write");
    }
    z.finish().expect("zip finish");
    buf.into_inner()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = PathBuf::from(
        std::env::args()
            .nth(1)
            .ok_or("usage: text_calibration OUT_DIR")?,
    );
    std::fs::create_dir_all(&out)?;
    let fonts = FontLibrary::bundled();
    let mut cases = Vec::new();
    for family in FAMILIES {
        for size in SIZES {
            for width in WIDTHS {
                let name = format!(
                    "{}-{}pt-{}",
                    family.to_lowercase().replace(' ', "-"),
                    size,
                    width
                );
                let mut paras = Vec::new();
                let mut ours = Vec::new();
                for (lang, tag, text) in [("en", "en-US", EN), ("vi", "vi-VN", VI)] {
                    for align in [Align::Left, Align::Justify] {
                        let props = ParagraphProps {
                            align,
                            line_spacing: LineSpacing::Single,
                            ..ParagraphProps::default()
                        };
                        let para =
                            Paragraph::plain(text, RunStyle::new(family, size)).with_props(props);
                        let laid = layout_paragraph(&fonts, &para, width)?;
                        let faces: Vec<String> = {
                            let mut f: Vec<String> = laid
                                .lines
                                .iter()
                                .flat_map(|l| l.spans.iter().map(|s| s.font.family.clone()))
                                .collect();
                            f.sort();
                            f.dedup();
                            f
                        };
                        ours.push(json!({
                            "lang": lang,
                            "align": if align == Align::Justify { "justify" } else { "left" },
                            "faces": faces,
                            "lines": laid.lines.iter().map(|l| json!({
                                "text": &laid.text[l.range.clone()],
                                "width": l.width_used,
                                "baseline": l.baseline,
                            })).collect::<Vec<_>>(),
                        }));
                        paras.push((text.to_string(), family, size, align, tag));
                    }
                }
                let file = format!("{name}.docx");
                std::fs::write(out.join(&file), docx(&paras, width))?;
                cases.push(json!({ "name": name, "family": family, "size": size, "width": width, "docx": file, "paragraphs": ours }));
            }
        }
    }
    std::fs::write(
        out.join("manifest.json"),
        serde_json::to_string_pretty(
            &json!({ "version": 1, "marginPt": MARGIN_TWIPS as f32 / 20.0, "cases": cases }),
        )?,
    )?;
    println!("{} cases written to {}", cases.len(), out.display());
    Ok(())
}
