//! Workbooks with drawings on the grid: a picture, shapes and a chart.

use std::path::Path;

use rust_xlsxwriter::{
    Color, Image, Shape, ShapeFormat, ShapeSolidFill, Workbook, XlsxError,
};

/// Drawings on the grid (`x-grid-drawings`). Sheet `Hình`: a red PNG over B2:D6, a
/// text box "Ghi chú QA" over F2:H6 and a filled green rectangle over B9:D12.
pub fn grid_drawings_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Hình")?;
    s.write_string(0, 0, "Drawings")?;
    let mut img = tiny_skia::Pixmap::new(8, 8).expect("pixmap");
    img.fill(tiny_skia::Color::from_rgba8(0xE0, 0x20, 0x20, 0xFF));
    let png = img.encode_png().expect("png");
    s.insert_image(1, 1, &Image::new_from_buffer(&png)?.set_scale_to_size(192, 100, false))?;
    s.insert_shape(1, 5, &Shape::textbox().set_text("Ghi chú QA").set_width(192).set_height(100))?;
    let green = ShapeFormat::new().set_solid_fill(&ShapeSolidFill::new().set_color(Color::RGB(0x00B050)));
    s.insert_shape(8, 1, &Shape::textbox().set_width(192).set_height(80).set_format(&green))?;
    wb.save(path)
}

/// Chart tools (`x-chart-edit`). Sheet `Biểu đồ`: Tháng / Doanh thu / Chi phí over
/// A1:C6 (T1..T5; 10..50 and 4..20) and a column chart of Doanh thu by Tháng titled
/// "Doanh thu theo tháng" over E2 (480 x 288 px, the only drawing: anchor 0).
pub fn chart_edit_xlsx(path: &Path) -> Result<(), XlsxError> {
    use rust_xlsxwriter::{Chart, ChartType};
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Biểu đồ")?;
    for (c, h) in ["Tháng", "Doanh thu", "Chi phí"].iter().enumerate() {
        s.write_string(0, c as u16, *h)?;
    }
    for r in 1..6u32 {
        s.write_string(r, 0, format!("T{r}").as_str())?;
        s.write_number(r, 1, f64::from(r * 10))?;
        s.write_number(r, 2, f64::from(r * 4))?;
    }
    let mut chart = Chart::new(ChartType::Column);
    chart.title().set_name("Doanh thu theo tháng");
    chart.add_series().set_name("='Biểu đồ'!$B$1").set_categories("='Biểu đồ'!$A$2:$A$6").set_values("='Biểu đồ'!$B$2:$B$6");
    s.insert_chart(1, 4, &chart)?;
    wb.save(path)
}
