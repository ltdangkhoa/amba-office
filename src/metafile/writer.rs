//! Synthetic WMF and EMF files for tests and fuzz seeds (the app's tests use them through
//! `test-support`). Only the records the tests need; nothing here is a general writer.

fn put16(v: &mut Vec<u8>, x: i16) {
    v.extend_from_slice(&x.to_le_bytes());
}

fn put32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}

/// A 24-bit bottom-up DIB (info header and pixels) of `w` x `h` pixels, every pixel `rgb`
/// (`0xRRGGBB`), or the pixels of `pixels` (row-major, top row first) when given.
pub fn dib24(w: u32, h: u32, rgb: u32, pixels: Option<&[u32]>) -> Vec<u8> {
    let mut v = Vec::new();
    put32(&mut v, 40);
    put32(&mut v, w);
    put32(&mut v, h);
    put16(&mut v, 1);
    put16(&mut v, 24);
    for _ in 0..6 {
        put32(&mut v, 0);
    }
    let stride = (w * 3).div_ceil(4) * 4;
    for y in (0..h).rev() {
        let mut row = Vec::new();
        for x in 0..w {
            let c = pixels.map_or(rgb, |p| p[(y * w + x) as usize]);
            row.extend_from_slice(&[c as u8, (c >> 8) as u8, (c >> 16) as u8]);
        }
        row.resize(stride as usize, 0);
        v.extend_from_slice(&row);
    }
    v
}

/// A small chart preview as an EMF, 400 x 240 pixels: a white panel, a red bar, a blue bar, a
/// green dot and a title ("Doanh thu").
pub fn chart_emf() -> Vec<u8> {
    let mut e = Emf::new(400, 240);
    e.create_pen(1, 5, 0, 0).select(1);
    e.create_brush(2, rgb(0xFFFFFF)).select(2);
    e.rectangle(0, 0, 400, 240);
    e.create_brush(3, rgb(0xFF0000)).select(3);
    e.rectangle(40, 100, 120, 220);
    e.create_brush(4, rgb(0x0000FF)).select(4);
    e.rectangle(160, 60, 240, 220);
    e.create_brush(5, rgb(0x00A000)).select(5);
    e.ellipse(280, 150, 360, 220);
    e.create_font(6, -28, "Calibri").select(6);
    e.bk_mode(1);
    e.text_color(rgb(0x202020));
    e.text_out(40, 20, "Doanh thu");
    e.finish()
}

/// A small logo as a placeable WMF, 2 x 1 inch: an orange panel, a blue disc and a name.
pub fn logo_wmf() -> Vec<u8> {
    let mut m = Wmf::placeable(200, 100, 100);
    m.create_pen(5, 0, 0).select(0);
    m.create_brush(0, rgb(0xFF8000)).select(1);
    m.rectangle(0, 0, 200, 100);
    m.create_brush(0, rgb(0x0040C0)).select(2);
    m.ellipse(10, 10, 90, 90);
    m.create_font(-24, "Arial").select(3);
    m.bk_mode(1);
    m.text_color(rgb(0xFFFFFF));
    m.text_out(100, 35, "AMBA");
    m.finish()
}

/// A WMF under construction. Coordinates are logical units; colours `0x00BBGGRR` as GDI
/// stores them (use [`rgb`]).
pub struct Wmf {
    out: Vec<u8>,
    bbox: Option<(i16, i16, i16, i16, u16)>,
    max_record: u32,
    objects: u16,
}

/// GDI `COLORREF` of an `0xRRGGBB` value.
pub fn rgb(c: u32) -> u32 {
    ((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF)
}

impl Wmf {
    /// A placeable WMF whose frame is `w` x `h` units at `inch` units per inch, with the
    /// window set to the frame.
    pub fn placeable(w: i16, h: i16, inch: u16) -> Wmf {
        let mut m = Wmf {
            out: Vec::new(),
            bbox: Some((0, 0, w, h, inch)),
            max_record: 0,
            objects: 0,
        };
        m.window(0, 0, w, h);
        m
    }

    /// A WMF without the placeable header (as OfficeArt stores them).
    pub fn bare() -> Wmf {
        Wmf {
            out: Vec::new(),
            bbox: None,
            max_record: 0,
            objects: 0,
        }
    }

    /// Appends a record; `params` are given in the order of the GDI call and written
    /// reversed by word, as the format stores them.
    pub fn record(&mut self, func: u16, params: &[i16]) -> &mut Wmf {
        let mut raw = Vec::new();
        for p in params.iter().rev() {
            put16(&mut raw, *p);
        }
        self.raw(func, &raw)
    }

    /// Appends a record with its parameter bytes as they are.
    pub fn raw(&mut self, func: u16, params: &[u8]) -> &mut Wmf {
        let words = (6 + params.len()).div_ceil(2) as u32;
        put32(&mut self.out, words);
        put16(&mut self.out, func as i16);
        self.out.extend_from_slice(params);
        if params.len() % 2 == 1 {
            self.out.push(0);
        }
        self.max_record = self.max_record.max(words);
        self
    }

    /// `SetWindowOrg` and `SetWindowExt`.
    pub fn window(&mut self, x: i16, y: i16, w: i16, h: i16) -> &mut Wmf {
        self.record(0x020B, &[x, y]);
        self.record(0x020C, &[w, h])
    }

    /// `CreatePenIndirect`.
    pub fn create_pen(&mut self, style: u16, width: i16, color: u32) -> &mut Wmf {
        let mut p = Vec::new();
        put16(&mut p, style as i16);
        put16(&mut p, width);
        put16(&mut p, 0);
        put32(&mut p, color);
        self.objects += 1;
        self.raw(0x02FA, &p)
    }

    /// `CreateBrushIndirect` (style 0 solid, 1 hollow).
    pub fn create_brush(&mut self, style: u16, color: u32) -> &mut Wmf {
        let mut p = Vec::new();
        put16(&mut p, style as i16);
        put32(&mut p, color);
        put16(&mut p, 0);
        self.objects += 1;
        self.raw(0x02FC, &p)
    }

    /// `CreateFontIndirect` with the given height (negative: character height).
    pub fn create_font(&mut self, height: i16, face: &str) -> &mut Wmf {
        let mut p = Vec::new();
        put16(&mut p, height);
        for _ in 0..4 {
            put16(&mut p, 0);
        }
        put16(&mut p, 400);
        p.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0]);
        let mut name = face.as_bytes().to_vec();
        name.resize(32, 0);
        p.extend_from_slice(&name);
        self.objects += 1;
        self.raw(0x02FB, &p)
    }

    /// `SelectObject`.
    pub fn select(&mut self, index: i16) -> &mut Wmf {
        self.record(0x012D, &[index])
    }

    /// `DeleteObject`.
    pub fn delete(&mut self, index: i16) -> &mut Wmf {
        self.record(0x01F0, &[index])
    }

    /// `Rectangle`.
    pub fn rectangle(&mut self, l: i16, t: i16, r: i16, b: i16) -> &mut Wmf {
        self.record(0x041B, &[l, t, r, b])
    }

    /// `Ellipse`.
    pub fn ellipse(&mut self, l: i16, t: i16, r: i16, b: i16) -> &mut Wmf {
        self.record(0x0418, &[l, t, r, b])
    }

    /// `Polygon`.
    pub fn polygon(&mut self, pts: &[(i16, i16)]) -> &mut Wmf {
        self.poly(0x0324, pts)
    }

    /// `Polyline`.
    pub fn polyline(&mut self, pts: &[(i16, i16)]) -> &mut Wmf {
        self.poly(0x0325, pts)
    }

    fn poly(&mut self, func: u16, pts: &[(i16, i16)]) -> &mut Wmf {
        let mut p = Vec::new();
        put16(&mut p, pts.len() as i16);
        for (x, y) in pts {
            put16(&mut p, *x);
            put16(&mut p, *y);
        }
        self.raw(func, &p)
    }

    /// `MoveTo`.
    pub fn move_to(&mut self, x: i16, y: i16) -> &mut Wmf {
        self.record(0x0214, &[x, y])
    }

    /// `LineTo`.
    pub fn line_to(&mut self, x: i16, y: i16) -> &mut Wmf {
        self.record(0x0213, &[x, y])
    }

    /// `SetTextColor`.
    pub fn text_color(&mut self, color: u32) -> &mut Wmf {
        let mut p = Vec::new();
        put32(&mut p, color);
        self.raw(0x0209, &p)
    }

    /// `SetBkMode` (1 transparent, 2 opaque).
    pub fn bk_mode(&mut self, mode: i16) -> &mut Wmf {
        self.record(0x0102, &[mode])
    }

    /// `TextOut`.
    pub fn text_out(&mut self, x: i16, y: i16, text: &str) -> &mut Wmf {
        let mut p = Vec::new();
        put16(&mut p, text.len() as i16);
        p.extend_from_slice(text.as_bytes());
        if text.len() % 2 == 1 {
            p.push(0);
        }
        put16(&mut p, y);
        put16(&mut p, x);
        self.raw(0x0521, &p)
    }

    /// `IntersectClipRect`.
    pub fn clip(&mut self, l: i16, t: i16, r: i16, b: i16) -> &mut Wmf {
        self.record(0x0416, &[l, t, r, b])
    }

    /// `SaveDC`.
    pub fn save(&mut self) -> &mut Wmf {
        self.record(0x001E, &[])
    }

    /// `RestoreDC` (-1: the last save).
    pub fn restore(&mut self, rel: i16) -> &mut Wmf {
        self.record(0x0127, &[rel])
    }

    /// `StretchDIBits` of `dib` (header and pixels) into the destination rectangle.
    pub fn stretch_dib(
        &mut self,
        dib: &[u8],
        src: (i16, i16, i16, i16),
        dest: (i16, i16, i16, i16),
    ) -> &mut Wmf {
        let mut p = Vec::new();
        put32(&mut p, 0x00CC_0020);
        put16(&mut p, 0);
        // srcH, srcW, ySrc, xSrc, destH, destW, yDst, xDst.
        for v in [src.3, src.2, src.1, src.0, dest.3, dest.2, dest.1, dest.0] {
            put16(&mut p, v);
        }
        p.extend_from_slice(dib);
        self.raw(0x0F43, &p)
    }

    /// The file: headers, the records and EOF.
    pub fn finish(mut self) -> Vec<u8> {
        self.raw(0, &[]);
        let mut out = Vec::new();
        if let Some((l, t, r, b, inch)) = self.bbox {
            put32(&mut out, 0x9AC6_CDD7);
            put16(&mut out, 0);
            for v in [l, t, r, b] {
                put16(&mut out, v);
            }
            put16(&mut out, inch as i16);
            put32(&mut out, 0);
            put16(&mut out, 0);
        }
        put16(&mut out, 1);
        put16(&mut out, 9);
        put16(&mut out, 0x300);
        put32(&mut out, (9 + self.out.len() / 2) as u32);
        put16(&mut out, self.objects as i16);
        put32(&mut out, self.max_record);
        put16(&mut out, 0);
        out.extend_from_slice(&self.out);
        out
    }
}

/// An EMF under construction. The frame is `w` x `h` device pixels at 96 dpi.
pub struct Emf {
    out: Vec<u8>,
    bounds: (i32, i32),
    records: u32,
}

impl Emf {
    /// An EMF of `w` x `h` pixels (reference device 960 x 960 px = 254 x 254 mm, as the
    /// header says).
    pub fn new(w: i32, h: i32) -> Emf {
        Emf {
            out: Vec::new(),
            bounds: (w, h),
            records: 0,
        }
    }

    /// Appends a record: `payload` follows the type and size fields.
    pub fn record(&mut self, kind: u32, payload: &[u8]) -> &mut Emf {
        let size = (8 + payload.len()).div_ceil(4) * 4;
        put32(&mut self.out, kind);
        put32(&mut self.out, size as u32);
        self.out.extend_from_slice(payload);
        self.out
            .resize(self.out.len() + size - 8 - payload.len(), 0);
        self.records += 1;
        self
    }

    fn ints(&mut self, kind: u32, v: &[i32]) -> &mut Emf {
        let mut p = Vec::new();
        for x in v {
            put32(&mut p, *x as u32);
        }
        self.record(kind, &p)
    }

    /// `SetMapMode`.
    pub fn map_mode(&mut self, mode: u32) -> &mut Emf {
        self.ints(17, &[mode as i32])
    }

    /// `SetWindowExtEx`, `SetViewportExtEx`.
    pub fn window_viewport(&mut self, w: i32, h: i32, vw: i32, vh: i32) -> &mut Emf {
        self.ints(9, &[w, h]);
        self.ints(11, &[vw, vh])
    }

    /// `CreatePen` (handle, style, width, colour).
    pub fn create_pen(&mut self, ih: u32, style: u32, width: i32, color: u32) -> &mut Emf {
        self.ints(38, &[ih as i32, style as i32, width, 0, color as i32])
    }

    /// `CreateBrushIndirect` (solid).
    pub fn create_brush(&mut self, ih: u32, color: u32) -> &mut Emf {
        self.ints(39, &[ih as i32, 0, color as i32, 0])
    }

    /// `SelectObject`.
    pub fn select(&mut self, ih: u32) -> &mut Emf {
        self.ints(37, &[ih as i32])
    }

    /// `Rectangle`.
    pub fn rectangle(&mut self, l: i32, t: i32, r: i32, b: i32) -> &mut Emf {
        self.ints(43, &[l, t, r, b])
    }

    /// `Ellipse`.
    pub fn ellipse(&mut self, l: i32, t: i32, r: i32, b: i32) -> &mut Emf {
        self.ints(42, &[l, t, r, b])
    }

    /// `MoveToEx`.
    pub fn move_to(&mut self, x: i32, y: i32) -> &mut Emf {
        self.ints(27, &[x, y])
    }

    /// `LineTo`.
    pub fn line_to(&mut self, x: i32, y: i32) -> &mut Emf {
        self.ints(54, &[x, y])
    }

    fn poly16(&mut self, kind: u32, pts: &[(i16, i16)]) -> &mut Emf {
        let mut p = Vec::new();
        for _ in 0..4 {
            put32(&mut p, 0);
        }
        put32(&mut p, pts.len() as u32);
        for (x, y) in pts {
            put16(&mut p, *x);
            put16(&mut p, *y);
        }
        self.record(kind, &p)
    }

    /// `Polygon16`.
    pub fn polygon16(&mut self, pts: &[(i16, i16)]) -> &mut Emf {
        self.poly16(86, pts)
    }

    /// `Polyline16`.
    pub fn polyline16(&mut self, pts: &[(i16, i16)]) -> &mut Emf {
        self.poly16(87, pts)
    }

    /// `PolyBezier16`.
    pub fn poly_bezier16(&mut self, pts: &[(i16, i16)]) -> &mut Emf {
        self.poly16(85, pts)
    }

    /// `BeginPath`, `EndPath`.
    pub fn begin_path(&mut self) -> &mut Emf {
        self.record(59, &[])
    }

    /// `EndPath`.
    pub fn end_path(&mut self) -> &mut Emf {
        self.record(60, &[])
    }

    /// `FillPath` (bounds ignored).
    pub fn fill_path(&mut self) -> &mut Emf {
        self.ints(62, &[0, 0, 0, 0])
    }

    /// `StrokePath` (bounds ignored).
    pub fn stroke_path(&mut self) -> &mut Emf {
        self.ints(64, &[0, 0, 0, 0])
    }

    /// `SetTextColor`.
    pub fn text_color(&mut self, color: u32) -> &mut Emf {
        self.ints(24, &[color as i32])
    }

    /// `SetBkMode`.
    pub fn bk_mode(&mut self, mode: u32) -> &mut Emf {
        self.ints(18, &[mode as i32])
    }

    /// `ExtCreateFontIndirectW` (handle, height, face).
    pub fn create_font(&mut self, ih: u32, height: i32, face: &str) -> &mut Emf {
        let mut p = Vec::new();
        put32(&mut p, ih);
        for v in [height, 0, 0, 0, 400] {
            put32(&mut p, v as u32);
        }
        p.extend_from_slice(&[0; 8]);
        let mut name: Vec<u16> = face.encode_utf16().collect();
        name.resize(32, 0);
        for u in name {
            p.extend_from_slice(&u.to_le_bytes());
        }
        self.record(82, &p)
    }

    /// `ExtTextOutW` at (`x`, `y`).
    pub fn text_out(&mut self, x: i32, y: i32, text: &str) -> &mut Emf {
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut p = Vec::new();
        for _ in 0..4 {
            put32(&mut p, 0);
        }
        put32(&mut p, 1);
        put32(&mut p, 0);
        put32(&mut p, 0);
        put32(&mut p, x as u32);
        put32(&mut p, y as u32);
        put32(&mut p, units.len() as u32);
        put32(&mut p, 76);
        put32(&mut p, 0);
        for _ in 0..4 {
            put32(&mut p, 0);
        }
        put32(&mut p, 0);
        for u in units {
            p.extend_from_slice(&u.to_le_bytes());
        }
        self.record(84, &p)
    }

    /// `SetWorldTransform`.
    pub fn world(&mut self, m: [f32; 6]) -> &mut Emf {
        let mut p = Vec::new();
        for v in m {
            put32(&mut p, v.to_bits());
        }
        self.record(35, &p)
    }

    /// `SaveDC`.
    pub fn save(&mut self) -> &mut Emf {
        self.record(33, &[])
    }

    /// `RestoreDC` (-1: the last save).
    pub fn restore(&mut self, rel: i32) -> &mut Emf {
        self.ints(34, &[rel])
    }

    /// `IntersectClipRect`.
    pub fn clip(&mut self, l: i32, t: i32, r: i32, b: i32) -> &mut Emf {
        self.ints(30, &[l, t, r, b])
    }

    /// `GdiComment` (an `EMF+` marker followed by junk).
    pub fn comment(&mut self, data: &[u8]) -> &mut Emf {
        let mut p = Vec::new();
        put32(&mut p, data.len() as u32);
        p.extend_from_slice(data);
        self.record(70, &p)
    }

    /// `StretchDIBits` of `dib` (info header and pixels in one block, as `dib24` makes it).
    pub fn stretch_dibits(
        &mut self,
        dib: &[u8],
        src: (i32, i32, i32, i32),
        dest: (i32, i32, i32, i32),
    ) -> &mut Emf {
        // Header, bounds, xDest, yDest, xSrc, ySrc, cxSrc, cySrc, offBmi, cbBmi, offBits,
        // cbBits, usage, rop, cxDest, cyDest.
        let bmi_len = 40usize;
        let mut p = Vec::new();
        for _ in 0..4 {
            put32(&mut p, 0);
        }
        for v in [dest.0, dest.1, src.0, src.1, src.2, src.3] {
            put32(&mut p, v as u32);
        }
        put32(&mut p, 80);
        put32(&mut p, bmi_len as u32);
        put32(&mut p, (80 + bmi_len) as u32);
        put32(&mut p, (dib.len() - bmi_len) as u32);
        put32(&mut p, 0);
        put32(&mut p, 0x00CC_0020);
        put32(&mut p, dest.2 as u32);
        put32(&mut p, dest.3 as u32);
        p.extend_from_slice(dib);
        self.record(81, &p)
    }

    /// The file: header, the records and EOF.
    pub fn finish(mut self) -> Vec<u8> {
        self.record(14, &[0; 12]);
        let mut h = Vec::new();
        put32(&mut h, 1);
        put32(&mut h, 88);
        // Bounds (device) and frame (0.01 mm at 96 dpi).
        let (w, hh) = self.bounds;
        for v in [0, 0, w - 1, hh - 1] {
            put32(&mut h, v as u32);
        }
        let mm = |px: i32| (f64::from(px) * 2540.0 / 96.0).round() as i32;
        for v in [0, 0, mm(w), mm(hh)] {
            put32(&mut h, v as u32);
        }
        put32(&mut h, 0x464D_4520);
        put32(&mut h, 0x0001_0000);
        put32(&mut h, (88 + self.out.len()) as u32);
        put32(&mut h, self.records + 1);
        put16(&mut h, 16);
        put16(&mut h, 0);
        put32(&mut h, 0);
        put32(&mut h, 0);
        put32(&mut h, 0);
        for v in [960, 960, 254, 254] {
            put32(&mut h, v);
        }
        h.extend_from_slice(&self.out);
        h
    }
}
