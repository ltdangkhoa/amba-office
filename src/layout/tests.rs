use super::variants::{findings, parts_of, subtract, variants};
use super::*;

/// The spike's labelled variant set (TASK-415) with the app's metrics: every broken
/// variant flagged at the right slide/block, nothing on the near-miss controls.
#[test]
fn labelled_variants_precision_and_recall() {
    let (mut tp, mut fp, mut fn_) = (0, 0, 0);
    let mut report = vec![];
    // Variants built on a third-party template need the AMBA repository's corpus.
    let host = crate::host_corpus::dir().is_some();
    for v in variants()
        .into_iter()
        .filter(|v| host || v.source.is_none())
    {
        let parts = parts_of((v.build)());
        let mut found = findings(&parts, v.deck);
        if let Some(src) = v.source {
            let bytes = crate::host_corpus::read(&format!("templates/{src}")).expect(src);
            let src_parts = crate::verifier::package::read_all(&bytes).unwrap();
            found = subtract(found, &findings(&src_parts, v.deck));
        }
        let mut hit = vec![false; v.expect.len()];
        let mut extra = vec![];
        for f in &found {
            match v
                .expect
                .iter()
                .position(|(k, a)| *k == f.sub && (*a == 0 || *a == f.at))
            {
                Some(i) => hit[i] = true,
                None => extra.push(f.message()),
            }
        }
        tp += hit.iter().filter(|h| **h).count();
        fn_ += hit.iter().filter(|h| !**h).count();
        fp += extra.len();
        if !(hit.iter().all(|h| *h) && extra.is_empty()) {
            report.push(format!(
                "{}: expected {:?}, found {:?}",
                v.name,
                v.expect,
                found.iter().map(|f| f.message()).collect::<Vec<_>>()
            ));
        }
    }
    eprintln!("layout variants: tp={tp} fp={fp} fn={fn_}");
    assert!(report.is_empty(), "{}", report.join("\n"));
    assert_eq!((fp, fn_), (0, 0));
    if host {
        assert_eq!(tp, 19);
    }
}

#[test]
fn noto_metrics_measure_the_bundled_face() {
    use crate::verifier::layout::Metrics;
    let m = NotoMetrics;
    assert!(m.advance_em('M') > m.advance_em('i'));
    assert!(
        (m.advance_em('a') - 0.56).abs() < 0.1,
        "{}",
        m.advance_em('a')
    );
    assert!((m.width_factor("Calibri Light") - 0.86).abs() < 1e-9);
    assert_eq!(m.width_factor("Some Customer Font"), 1.0);
}

#[test]
fn shape_json_reports_fit_overflow_and_pending_shrink() {
    let s = ShapeFit {
        slide: 1,
        id: "3".into(),
        name: "Content".into(),
        placeholder: Some("body".into()),
        autofit: "normAutofit".into(),
        text_pt: 894.04,
        avail_pt: 339.0,
        fits: false,
        overflow_pt: 555.04,
        min_font_pt: Some(20.0),
        shrink_needed: Some(0.275),
        font_scale: None,
        para_pt: vec![],
    };
    let v = shape_json(&s);
    assert_eq!(v["fits"], false);
    assert_eq!(v["overflowPt"], 555.0);
    assert_eq!(v["fillPct"], 264.0);
    assert_eq!(v["minFontPt"], 20.0);
    assert_eq!(v["shrinkNeededPct"], 28.0);
    assert!(v.get("fontScalePct").is_none());
}

/// Dev aid: `AMBA_LAYOUT_SCAN=<file or dir> cargo test --lib layout_scan -- --ignored --nocapture`
/// prints the layout findings of every .pptx/.docx (eval outputs, before/after checks).
#[test]
#[ignore]
fn layout_scan() {
    let Some(root) = std::env::var_os("AMBA_LAYOUT_SCAN") else {
        return;
    };
    let root = std::path::PathBuf::from(root);
    let mut files: Vec<std::path::PathBuf> = if root.is_dir() {
        std::fs::read_dir(&root)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect()
    } else {
        vec![root]
    };
    files.sort();
    let mut total = 0;
    for f in files {
        let ext = f
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let Ok(parts) = std::fs::read(&f)
            .map_err(|e| e.to_string())
            .and_then(|b| crate::verifier::package::read_all(&b))
        else {
            continue;
        };
        let found = match ext.as_str() {
            "pptx" | "potx" => {
                let r = pptx(&parts);
                if std::env::var_os("AMBA_LAYOUT_SHAPES").is_some() {
                    for s in &r.shapes {
                        eprintln!(
                            "  s{} #{} {:?} {:?} {} text={:.0} avail={:.0} min={:?} shrink={:?}",
                            s.slide,
                            s.id,
                            s.name,
                            s.placeholder,
                            s.autofit,
                            s.text_pt,
                            s.avail_pt,
                            s.min_font_pt,
                            s.shrink_needed
                        );
                    }
                }
                r.findings
            }
            "docx" | "dotx" => docx(&parts).0,
            _ => continue,
        };
        total += found.len();
        eprintln!("{} — {} findings", f.display(), found.len());
        for x in found {
            eprintln!("  {}", x.message());
        }
    }
    eprintln!("total {total}");
}
