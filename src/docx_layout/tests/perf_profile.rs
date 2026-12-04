//! Timing breakdown of the perf document (run with `--ignored --nocapture`).

use super::super::{flow, read, LayoutOptions};
use super::{fonts, perf_doc};
use crate::opc::Parts;

#[test]
#[ignore]
fn perf_profile() {
    let bytes = perf_doc::perf_docx();
    let f = fonts();
    let o = LayoutOptions::default();
    for _ in 0..3 {
        let t = std::time::Instant::now();
        let mut parts = Parts::open(bytes.clone()).unwrap();
        let t_open = t.elapsed();
        let t = std::time::Instant::now();
        let model = read::read(&mut parts, "word/document.xml", false, f).unwrap();
        let t_read = t.elapsed();
        let t = std::time::Instant::now();
        let fl = flow::Flow::new(f, &model, &o, None);
        let mut w = 0;
        for b in &model.body {
            let _ = fl.measure_block(b, 451.0).ok();
            w += 1;
        }
        let t_measure = t.elapsed();
        let t = std::time::Instant::now();
        let fl = flow::Flow::new(f, &model, &o, None).run().unwrap();
        let t_flow = t.elapsed();
        let t = std::time::Instant::now();
        let d = super::layout(&bytes);
        let t_all = t.elapsed();
        eprintln!(
            "open {:?} read {:?} measure({w}) {:?} flow {:?} all {:?} pages {}",
            t_open,
            t_read,
            t_measure,
            t_flow,
            t_all,
            fl.pages.len()
        );
        let t = std::time::Instant::now();
        let j = serde_json::to_vec(&d.fragments).unwrap();
        eprintln!("fragments json {} bytes {:?}", j.len(), t.elapsed());
    }
    let cache = super::super::LayoutCache::new();
    let t = std::time::Instant::now();
    let cold = cache.run(|| super::layout(&bytes));
    eprintln!("cached cold {:?} {:?}", t.elapsed(), cache.stats());
    let edited = perf_doc::package(
        perf_doc::body(108).replacen("Mục 54, đoạn 3:", "Mục 54, đoạn 3: thêm", 1),
        r#"<w:r><w:t xml:space="preserve">Tài liệu giả lập — chân trang</w:t></w:r>"#,
    );
    for _ in 0..3 {
        let t = std::time::Instant::now();
        let warm = cache.run(|| super::layout(&edited));
        eprintln!("cached warm edit {:?} {:?}", t.elapsed(), cache.stats());
        assert_eq!(warm, super::layout(&edited));
        assert_ne!(warm, cold);
    }
}

/// Stages of one typing write and the layout update after it on the 30-page document (run
/// with `--ignored --nocapture`): read, unzip, parse, edit, verify, layout.
#[test]
#[ignore]
fn typing_stages_profile() {
    use crate::docx::Document;
    use crate::edit_docx::{edit_full, Pre};
    use std::time::Instant;
    let bytes = perf_doc::package(perf_doc::body(21), "");
    let path = std::env::temp_dir().join(format!("amba-stages-{}.docx", std::process::id()));
    std::fs::write(&path, &bytes).unwrap();
    let (f, o) = (fonts(), LayoutOptions::default());
    let cache = super::super::LayoutCache::new();
    let _ = cache.run(|| crate::docx::toc::layout_fresh(&bytes, f, &o));
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
    for i in 0..4 {
        let t = Instant::now();
        let input = std::fs::read(&path).unwrap();
        let read = ms(t);
        let t = Instant::now();
        drop(Parts::open(input.clone()).unwrap());
        let unzip = ms(t);
        let t = Instant::now();
        drop(Document::open(input.clone()).unwrap());
        let open_parse = ms(t);
        let ops = crate::docx::ops::parse_ops(
            &serde_json::json!([{"op": "set_text", "block": 40, "text": format!("Typed {i}")}]),
        )
        .unwrap();
        let t = Instant::now();
        let out = edit_full(
            &input,
            Pre::default(),
            &ops,
            false,
            None,
            Default::default(),
            |_| Ok(()),
        )
        .unwrap();
        let edit_all = ms(t);
        let t = Instant::now();
        assert!(crate::gate_docx::verify_docx_edit(&input, &out.bytes, &out.scope, None).ok);
        let verify = ms(t);
        let t = Instant::now();
        let mut d2 = Document::open(out.bytes.clone()).unwrap();
        let _ = crate::docx::toc::find(&mut d2);
        let toc_open = ms(t);
        let t = Instant::now();
        let mut parts = Parts::open(out.bytes.clone()).unwrap();
        drop(read::read(&mut parts, "word/document.xml", false, fonts()).unwrap());
        let model = ms(t);
        let t = Instant::now();
        let _ = cache
            .run(|| crate::docx::toc::layout_fresh(&out.bytes, f, &o))
            .unwrap();
        let warm = ms(t);
        let mut pk = crate::verifier::package::Package::open(out.bytes.clone()).unwrap();
        let mut parse_line = String::new();
        for name in pk.names() {
            if !name.ends_with(".xml") && !name.ends_with(".rels") {
                continue;
            }
            let t = Instant::now();
            let raw = pk.read(&name).unwrap();
            let unz = ms(t);
            let t = Instant::now();
            let d = crate::verifier::xml::parse(&raw).unwrap();
            let p = ms(t);
            let t = Instant::now();
            let c = d.clone();
            let cl = ms(t);
            drop(c);
            if p > 0.1 {
                parse_line += &format!(
                    " {name}({}K) unzip {unz:.2} parse {p:.2} clone {cl:.2};",
                    raw.len() / 1024
                );
            }
        }
        eprintln!("parts:{parse_line}");
        std::fs::write(&path, &out.bytes).unwrap();
        eprintln!(
            "read {read:.1} unzip {unzip:.1} open+parse {open_parse:.1} edit {edit_all:.1} verify {verify:.1} | toc open {toc_open:.1} unzip+model {model:.1} layout warm {warm:.1}"
        );
    }
    let _ = std::fs::remove_file(&path);
}
