//! A worksheet's print settings as stored in the file: `sheetPr/pageSetUpPr`,
//! `printOptions`, `pageMargins`, `pageSetup`, `headerFooter`, `rowBreaks` and `colBreaks`.
//! Defaults are Excel's for an element or attribute that is missing. The print area and print
//! titles are defined names of the workbook ([`super::ViewWorkbook::defined_names`]).

use quick_xml::events::Event;

use super::xml::{attr, bool_attr, num_attr, xml_reader};

/// Page orientation (`pageSetup orientation`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Orientation {
    /// Taller than wide (also Excel's `default`).
    #[default]
    Portrait,
    /// Wider than tall.
    Landscape,
}

/// The order pages are numbered and printed in (`pageSetup pageOrder`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PageOrder {
    /// Down the first band of columns, then over to the next band (Excel's default).
    #[default]
    DownThenOver,
    /// Across the first band of rows, then down.
    OverThenDown,
}

/// Page margins in inches (`pageMargins`); Excel's "Normal" margins by default.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Margins {
    /// Left margin.
    pub left: f64,
    /// Right margin.
    pub right: f64,
    /// Top margin (the body starts below it).
    pub top: f64,
    /// Bottom margin.
    pub bottom: f64,
    /// Distance from the top edge to the header.
    pub header: f64,
    /// Distance from the bottom edge to the footer.
    pub footer: f64,
}

impl Default for Margins {
    fn default() -> Margins {
        Margins {
            left: 0.7,
            right: 0.7,
            top: 0.75,
            bottom: 0.75,
            header: 0.3,
            footer: 0.3,
        }
    }
}

/// Header and footer texts with Excel's `&` codes (`headerFooter`), as stored.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeaderFooter {
    /// Header of odd pages (of every page unless `different_odd_even`).
    pub odd_header: String,
    /// Footer of odd pages.
    pub odd_footer: String,
    /// Header of even pages, used when `different_odd_even`.
    pub even_header: String,
    /// Footer of even pages, used when `different_odd_even`.
    pub even_footer: String,
    /// Header of the first page, used when `different_first`.
    pub first_header: String,
    /// Footer of the first page, used when `different_first`.
    pub first_footer: String,
    /// `differentOddEven`.
    pub different_odd_even: bool,
    /// `differentFirst`.
    pub different_first: bool,
}

/// A worksheet's print settings.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageSetup {
    /// `paperSize` (1 Letter, 9 A4, …); `None` when the file does not say.
    pub paper_size: Option<u32>,
    /// Orientation.
    pub orientation: Orientation,
    /// Print scale in percent (10–400), used unless `fit_to_page`.
    pub scale: u32,
    /// `sheetPr/pageSetUpPr fitToPage`: scale to `fit_to_width` × `fit_to_height` pages.
    pub fit_to_page: bool,
    /// Pages wide when fitting; 0 = as many as needed.
    pub fit_to_width: u32,
    /// Pages tall when fitting; 0 = as many as needed.
    pub fit_to_height: u32,
    /// Page order.
    pub page_order: PageOrder,
    /// The first page number, when `useFirstPageNumber` is set.
    pub first_page_number: Option<u32>,
    /// Margins.
    pub margins: Margins,
    /// `printOptions horizontalCentered`.
    pub center_horizontally: bool,
    /// `printOptions verticalCentered`.
    pub center_vertically: bool,
    /// `printOptions gridLines`: print the gridlines (off by default, as in Excel).
    pub grid_lines: bool,
    /// `printOptions headings`: print row numbers and column letters.
    pub headings: bool,
    /// Header and footer.
    pub header_footer: HeaderFooter,
    /// Manual row breaks: a new page starts at each of these 0-based rows.
    pub row_breaks: Vec<u32>,
    /// Manual column breaks: a new page starts at each of these 0-based columns.
    pub col_breaks: Vec<u32>,
}

impl Default for PageSetup {
    fn default() -> PageSetup {
        PageSetup {
            paper_size: None,
            orientation: Orientation::Portrait,
            scale: 100,
            fit_to_page: false,
            fit_to_width: 1,
            fit_to_height: 1,
            page_order: PageOrder::DownThenOver,
            first_page_number: None,
            margins: Margins::default(),
            center_horizontally: false,
            center_vertically: false,
            grid_lines: false,
            headings: false,
            header_footer: HeaderFooter::default(),
            row_breaks: Vec::new(),
            col_breaks: Vec::new(),
        }
    }
}

impl PageSetup {
    /// Reads the print elements of a worksheet (any order, any prefix); anything missing or
    /// malformed keeps its default.
    pub fn parse(xml: &[u8]) -> PageSetup {
        let mut s = PageSetup::default();
        if xml.is_empty() {
            return s;
        }
        let mut reader = xml_reader(xml);
        let mut buf = Vec::new();
        // The header/footer element whose text is being read, and which break list is open.
        let mut text_of: Option<Vec<u8>> = None;
        let mut text = String::new();
        let mut breaks_rows: Option<bool> = None;
        while let Ok(ev) = reader.read_event_into(&mut buf) {
            match ev {
                Event::Start(e) | Event::Empty(e) => match e.local_name().as_ref().as_bytes() {
                    b"pageSetUpPr" => s.fit_to_page = bool_attr(&e, b"fitToPage"),
                    b"printOptions" => {
                        s.center_horizontally = bool_attr(&e, b"horizontalCentered");
                        s.center_vertically = bool_attr(&e, b"verticalCentered");
                        s.grid_lines = bool_attr(&e, b"gridLines");
                        s.headings = bool_attr(&e, b"headings");
                    }
                    b"pageMargins" => {
                        let m = &mut s.margins;
                        for (key, slot) in [
                            (&b"left"[..], &mut m.left),
                            (b"right", &mut m.right),
                            (b"top", &mut m.top),
                            (b"bottom", &mut m.bottom),
                            (b"header", &mut m.header),
                            (b"footer", &mut m.footer),
                        ] {
                            if let Some(v) = num_attr::<f64>(&e, key) {
                                if v.is_finite() && (0.0..=49.0).contains(&v) {
                                    *slot = v;
                                }
                            }
                        }
                    }
                    b"pageSetup" => {
                        s.paper_size = num_attr(&e, b"paperSize");
                        if attr(&e, b"orientation").as_deref() == Some("landscape") {
                            s.orientation = Orientation::Landscape;
                        }
                        if let Some(v) = num_attr::<u32>(&e, b"scale") {
                            s.scale = v.clamp(10, 400);
                        }
                        if let Some(v) = num_attr(&e, b"fitToWidth") {
                            s.fit_to_width = v;
                        }
                        if let Some(v) = num_attr(&e, b"fitToHeight") {
                            s.fit_to_height = v;
                        }
                        if attr(&e, b"pageOrder").as_deref() == Some("overThenDown") {
                            s.page_order = PageOrder::OverThenDown;
                        }
                        if bool_attr(&e, b"useFirstPageNumber") {
                            s.first_page_number = num_attr(&e, b"firstPageNumber");
                        }
                    }
                    b"headerFooter" => {
                        s.header_footer.different_odd_even = bool_attr(&e, b"differentOddEven");
                        s.header_footer.different_first = bool_attr(&e, b"differentFirst");
                    }
                    n @ (b"oddHeader" | b"oddFooter" | b"evenHeader" | b"evenFooter"
                    | b"firstHeader" | b"firstFooter") => {
                        text_of = Some(n.to_vec());
                        text.clear();
                    }
                    b"rowBreaks" => breaks_rows = Some(true),
                    b"colBreaks" => breaks_rows = Some(false),
                    b"brk" => {
                        if let (Some(rows), Some(id)) = (breaks_rows, num_attr::<u32>(&e, b"id")) {
                            if id > 0 {
                                if rows {
                                    s.row_breaks.push(id);
                                } else {
                                    s.col_breaks.push(id);
                                }
                            }
                        }
                    }
                    _ => {}
                },
                Event::Text(t) if text_of.is_some() => text.push_str(&t),
                Event::GeneralRef(r) if text_of.is_some() => {
                    if let Ok(u) = crate::xml_ref::ref_text(&r) {
                        text.push_str(&u);
                    }
                }
                Event::End(e) => match e.local_name().as_ref().as_bytes() {
                    n if text_of.as_deref() == Some(n) => {
                        let hf = &mut s.header_footer;
                        let slot = match n {
                            b"oddHeader" => &mut hf.odd_header,
                            b"oddFooter" => &mut hf.odd_footer,
                            b"evenHeader" => &mut hf.even_header,
                            b"evenFooter" => &mut hf.even_footer,
                            b"firstHeader" => &mut hf.first_header,
                            _ => &mut hf.first_footer,
                        };
                        *slot = std::mem::take(&mut text);
                        text_of = None;
                    }
                    b"rowBreaks" | b"colBreaks" => breaks_rows = None,
                    _ => {}
                },
                Event::Eof => break,
                _ => {}
            }
            buf.clear();
        }
        for v in [&mut s.row_breaks, &mut s.col_breaks] {
            v.sort_unstable();
            v.dedup();
        }
        s
    }
}

/// A defined name of the workbook (`definedNames/definedName`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct DefinedName {
    /// The name (`_xlnm.Print_Area` for the print area).
    pub name: String,
    /// The sheet (tab index) the name is local to, `None` for a workbook-wide name.
    pub local_sheet: Option<usize>,
    /// The formula text, for example `'Báo cáo'!$A$1:$H$40`.
    pub value: String,
    /// Kept from the lists of a spreadsheet, which formulas may still use.
    pub hidden: bool,
}
