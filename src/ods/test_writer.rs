//! Synthetic `.ods` packages: a zip with `mimetype`, `content.xml` and optional `styles.xml`,
//! `settings.xml` and a manifest.

use std::io::Write as _;

use zip::write::SimpleFileOptions;

const NAMESPACES: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:number="urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" xmlns:config="urn:oasis:names:tc:opendocument:xmlns:config:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:calcext="urn:org:documentfoundation:names:experimental:calc:xmlns:calcext:1.0" xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0""#;

/// `content.xml` from the automatic styles and the `table:table` elements.
pub fn content(automatic_styles: &str, tables: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content {NAMESPACES} office:version="1.3"><office:automatic-styles>{automatic_styles}</office:automatic-styles><office:body><office:spreadsheet>{tables}</office:spreadsheet></office:body></office:document-content>"#
    )
}

/// `styles.xml` from the contents of `office:styles`.
pub fn styles(named: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document-styles {NAMESPACES} office:version="1.3"><office:styles>{named}</office:styles></office:document-styles>"#
    )
}

/// `settings.xml` with one view: the active sheet, and `(sheet, columns, rows)` frozen panes.
pub fn settings(active: &str, frozen: &[(&str, u32, u32)]) -> String {
    let mut tables = String::new();
    for (name, cols, rows) in frozen {
        let mode = |n: u32| if n > 0 { 2 } else { 0 };
        tables.push_str(&format!(
            r#"<config:config-item-map-entry config:name="{name}"><config:config-item config:name="HorizontalSplitMode" config:type="short">{}</config:config-item><config:config-item config:name="VerticalSplitMode" config:type="short">{}</config:config-item><config:config-item config:name="HorizontalSplitPosition" config:type="int">{cols}</config:config-item><config:config-item config:name="VerticalSplitPosition" config:type="int">{rows}</config:config-item></config:config-item-map-entry>"#,
            mode(*cols),
            mode(*rows)
        ));
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document-settings {NAMESPACES} office:version="1.3"><office:settings><config:config-item-set config:name="ooo:view-settings"><config:config-item-map-indexed config:name="Views"><config:config-item-map-entry><config:config-item config:name="ActiveTable" config:type="string">{active}</config:config-item><config:config-item-map-named config:name="Tables">{tables}</config:config-item-map-named></config:config-item-map-entry></config:config-item-map-indexed></config:config-item-set></office:settings></office:document-settings>"#
    )
}

/// The manifest of an encrypted package (it names `manifest:encryption-data`).
pub fn encrypted_manifest() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><manifest:manifest {NAMESPACES}><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"><manifest:encryption-data manifest:checksum-type="SHA1/1K" manifest:checksum="AAAA"/></manifest:file-entry></manifest:manifest>"#
    )
}

/// A zip package with the given parts (`mimetype` first, stored).
pub fn package(parts: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, body) in parts {
        let method = if *name == "mimetype" {
            zip::CompressionMethod::Stored
        } else {
            zip::CompressionMethod::Deflated
        };
        zip.start_file(
            *name,
            SimpleFileOptions::default().compression_method(method),
        )
        .expect("zip entry");
        zip.write_all(body.as_bytes()).expect("zip write");
    }
    zip.finish().expect("zip finish").into_inner()
}

/// An `.ods` of `content.xml` and a plain manifest (calamine requires one).
pub fn ods(content_xml: &str) -> Vec<u8> {
    let manifest = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><manifest:manifest {NAMESPACES}><manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/></manifest:manifest>"#
    );
    package(&[
        ("mimetype", "application/vnd.oasis.opendocument.spreadsheet"),
        ("META-INF/manifest.xml", &manifest),
        ("content.xml", content_xml),
    ])
}

/// A small workbook: sheets `Sổ` (text, a number, a formula) and `Data` (one number).
pub fn sample_book() -> Vec<u8> {
    let tables = r#"<table:table table:name="Sổ"><table:table-column/><table:table-column/><table:table-row><table:table-cell office:value-type="string"><text:p>xin chào</text:p></table:table-cell><table:table-cell office:value-type="float" office:value="2"><text:p>2</text:p></table:table-cell></table:table-row><table:table-row><table:table-cell office:value-type="float" office:value="3"/><table:table-cell table:formula="of:=[.A2]*2" office:value-type="float" office:value="6"/></table:table-row></table:table><table:table table:name="Data"><table:table-row><table:table-cell office:value-type="float" office:value="7"/></table:table-row></table:table>"#;
    ods(&content("", tables))
}

/// Books for `pnpm run ods:diff`: every value type, text forms, merges, repeats and formulas.
pub fn corpus() -> Vec<(&'static str, Vec<u8>)> {
    let values = r#"<table:table table:name="Values"><table:table-row>
        <table:table-cell office:value-type="float" office:value="1.5"/>
        <table:table-cell office:value-type="percentage" office:value="0.25"/>
        <table:table-cell office:value-type="currency" office:value="9.5" office:currency="EUR"/>
        <table:table-cell office:value-type="date" office:date-value="2024-03-05"/>
        <table:table-cell office:value-type="date" office:date-value="2024-03-05T06:30:00"/>
        <table:table-cell office:value-type="time" office:time-value="PT12H30M00S"/>
        <table:table-cell office:value-type="boolean" office:boolean-value="true"/>
        <table:table-cell office:value-type="string"><text:p>xin <text:span>chào</text:span><text:s text:c="2"/>bạn</text:p><text:p>dòng hai</text:p></table:table-cell>
        </table:table-row>
        <table:table-row><table:table-cell office:value-type="float" office:value="4" table:number-columns-repeated="3"/><table:table-cell table:number-columns-repeated="1000"/></table:table-row>
        <table:table-row table:number-rows-repeated="2"><table:table-cell office:value-type="string"><text:p>r</text:p></table:table-cell></table:table-row>
        <table:table-row table:number-rows-repeated="100000"/>
        <table:table-row><table:table-cell table:number-columns-spanned="2" table:number-rows-spanned="2" office:value-type="string"><text:p>merged</text:p></table:table-cell><table:covered-table-cell/></table:table-row>
        <table:table-row><table:covered-table-cell table:number-columns-repeated="2"/></table:table-row>
        </table:table><table:table table:name="Second"><table:table-row><table:table-cell office:value-type="float" office:value="7"/></table:table-row></table:table>"#;
    let formulas = r#"<table:table table:name="Formulas"><table:table-row>
        <table:table-cell office:value-type="float" office:value="2"/>
        <table:table-cell office:value-type="float" office:value="3"/>
        <table:table-cell table:formula="of:=[.A1]+[.B1]" office:value-type="float" office:value="5"/>
        <table:table-cell table:formula="of:=SUM([.A1:.B1])" office:value-type="float" office:value="5"/>
        <table:table-cell table:formula="of:=[$Second.A1]*2" office:value-type="float" office:value="14"/>
        <table:table-cell table:formula="of:=IF([.A1]&gt;1;&quot;big&quot;;&quot;small&quot;)" office:value-type="string" office:string-value="big"><text:p>big</text:p></table:table-cell>
        <table:table-cell table:formula="of:=[.A1]=2" office:value-type="boolean" office:boolean-value="true"/>
        <table:table-cell table:formula="of:=ORG.OPENOFFICE.EASTERSUNDAY(2024)" office:value-type="float" office:value="45382"/>
        </table:table-row></table:table>"#;
    // calamine fails on white space between elements.
    let compact = |xml: &str| xml.lines().map(str::trim).collect::<String>();
    let second = r#"<table:table table:name="Second"><table:table-row><table:table-cell office:value-type="float" office:value="7"/></table:table-row></table:table>"#;
    vec![
        ("values.ods", ods(&content("", &compact(values)))),
        (
            "formulas.ods",
            ods(&content("", &compact(&format!("{formulas}{second}")))),
        ),
    ]
}
